//! SDL in, tool descriptors out.
//!
//! [`McpSurface::from_sdl`] reads every root query and mutation field tagged
//! `@mcp` and turns each into a [`ToolDescriptor`]: its name, description,
//! scope, input schema and default selection. Untagged fields are not tools.
//! Anything that cannot be a tool safely is an error, never a silent skip,
//! so a service can fail its build on it (research R2, R3).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use async_graphql::Positioned;
use async_graphql::parser::types::{
    BaseType, FieldDefinition, Type, TypeDefinition, TypeKind, TypeSystemDefinition,
};
use mbr_mcp_core::guard::annotations;
use rmcp::model::{JsonObject, Tool, ToolAnnotations};

use crate::MAX_BYTES_ARGUMENT;
use crate::directive::read_mcp_directive;
use crate::json_schema::field_input_schema;
use crate::selection::default_selection_for;

/// Which root a tool's field lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperationKind {
    Query,
    Mutation,
}

impl OperationKind {
    /// The GraphQL keyword that starts an operation on this root.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Mutation => "mutation",
        }
    }
}

/// Why an SDL cannot become a surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceError {
    /// The SDL does not parse.
    Parse(String),
    /// An `@mcp` invocation is malformed.
    Directive { field: String, reason: String },
    /// Two roots tag a field with the same name; tool names must be unique.
    DuplicateTool { name: String },
    /// A tagged field cannot be called as a tool (an `Upload` argument, an
    /// argument named `max_bytes`).
    Unexposable { field: String, reason: String },
    /// Subscriptions are never tools.
    TaggedSubscription { field: String },
    /// `@mcp` only means something on a query or mutation root field.
    TaggedNonRoot { type_name: String, field: String },
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "the schema does not parse: {e}"),
            Self::Directive { field, reason } => write!(f, "{field}: {reason}"),
            Self::DuplicateTool { name } => {
                write!(
                    f,
                    "{name}: tagged @mcp on more than one root; tool names must be unique"
                )
            }
            Self::Unexposable { field, reason } => {
                write!(f, "{field}: tagged @mcp but cannot be a tool: {reason}")
            }
            Self::TaggedSubscription { field } => {
                write!(f, "{field}: subscriptions are never tools; remove its @mcp")
            }
            Self::TaggedNonRoot { type_name, field } => write!(
                f,
                "{type_name}.{field}: @mcp only applies to query and mutation root fields"
            ),
        }
    }
}

impl std::error::Error for SurfaceError {}

/// One argument of a tool's field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolArgument {
    pub name: String,
    /// The full GraphQL type, as declared: `UUID!`, `[String!]`.
    pub graphql_type: String,
    /// The named type under any list and non-null wrappers: `UUID`.
    pub base_type: String,
    /// Non-null and without a default value: the caller must send it.
    pub required: bool,
}

/// Everything needed to list and call one generated tool.
#[derive(Debug, Clone)]
pub struct ToolDescriptor {
    /// The GraphQL field name, which is the tool name.
    pub name: String,
    /// The field's schema description.
    pub description: Option<String>,
    /// `@mcp(scope:)`.
    pub scope: String,
    /// `@mcp(writes:)`.
    pub writes: Option<String>,
    pub operation: OperationKind,
    pub arguments: Vec<ToolArgument>,
    /// The field's GraphQL return type, as declared.
    pub return_type: String,
    /// The JSON Schema of the tool's input, compacted, with `max_bytes`.
    pub input_schema: Arc<JsonObject>,
    /// The default selection set, or `None` for a scalar or enum result.
    pub selection: Option<String>,
    /// Whether the tool may remove or throw away what cannot be got back.
    /// Only a mutation can be; the service decides which, through
    /// [`McpSurface::mark_destructive`] (spec 121, G1).
    pub destructive: bool,
}

impl ToolDescriptor {
    /// The description a client sees: the schema's, then the scope.
    #[must_use]
    pub fn mcp_description(&self) -> String {
        let scope = format!("Scope: {}.", self.scope);
        match self.description.as_deref().map(str::trim) {
            Some(text) if !text.is_empty() => format!("{text}\n\n{scope}"),
            _ => scope,
        }
    }

    /// Queries are read-only. Mutations are not, and are destructive only
    /// when the service marked them so ([`McpSurface::mark_destructive`]):
    /// a client asks the person before calling one.
    #[must_use]
    pub fn annotations(&self) -> ToolAnnotations {
        match self.operation {
            OperationKind::Query => annotations::read_only(),
            OperationKind::Mutation => {
                let mut a = ToolAnnotations::new();
                a.read_only_hint = Some(false);
                a.destructive_hint = Some(self.destructive);
                a
            }
        }
    }

    /// The rmcp tool `tools/list` returns.
    #[must_use]
    pub fn to_tool(&self) -> Tool {
        Tool::new(
            self.name.clone(),
            self.mcp_description(),
            Arc::clone(&self.input_schema),
        )
        .with_annotations(self.annotations())
    }

    /// The argument called `name`, if the field has one.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&ToolArgument> {
        self.arguments.iter().find(|a| a.name == name)
    }
}

/// The parsed SDL, indexed by type name, with its roots resolved.
#[derive(Debug, Clone, Default)]
pub struct SchemaIndex {
    types: HashMap<String, TypeDefinition>,
    order: Vec<String>,
    query: Option<String>,
    mutation: Option<String>,
    subscription: Option<String>,
}

impl SchemaIndex {
    /// Parses `sdl`. Roots come from the `schema { .. }` block, else the
    /// conventional `Query`, `Mutation` and `Subscription`. `extend type`
    /// definitions are merged into their type.
    ///
    /// # Errors
    ///
    /// [`SurfaceError::Parse`] when the SDL does not parse.
    pub fn parse(sdl: &str) -> Result<Self, SurfaceError> {
        let document = async_graphql::parser::parse_schema(sdl)
            .map_err(|e| SurfaceError::Parse(e.to_string()))?;
        let mut index = Self::default();
        for definition in document.definitions {
            match definition {
                TypeSystemDefinition::Schema(schema) => {
                    let schema = schema.node;
                    let name =
                        |n: Option<Positioned<async_graphql::Name>>| n.map(|n| n.node.to_string());
                    index.query = name(schema.query).or(index.query);
                    index.mutation = name(schema.mutation).or(index.mutation);
                    index.subscription = name(schema.subscription).or(index.subscription);
                }
                TypeSystemDefinition::Type(ty) => index.add_type(ty.node),
                TypeSystemDefinition::Directive(_) => {}
            }
        }
        let fallback = |root: &mut Option<String>, conventional: &str, types: &HashMap<_, _>| {
            if root.is_none() && types.contains_key(conventional) {
                *root = Some(conventional.to_owned());
            }
        };
        fallback(&mut index.query, "Query", &index.types);
        fallback(&mut index.mutation, "Mutation", &index.types);
        fallback(&mut index.subscription, "Subscription", &index.types);
        Ok(index)
    }

    fn add_type(&mut self, ty: TypeDefinition) {
        let name = ty.name.node.to_string();
        let Some(existing) = self.types.get_mut(&name) else {
            self.order.push(name.clone());
            self.types.insert(name, ty);
            return;
        };
        match (&mut existing.kind, ty.kind) {
            (TypeKind::Object(a), TypeKind::Object(b)) => a.fields.extend(b.fields),
            (TypeKind::Interface(a), TypeKind::Interface(b)) => a.fields.extend(b.fields),
            (TypeKind::InputObject(a), TypeKind::InputObject(b)) => a.fields.extend(b.fields),
            (TypeKind::Enum(a), TypeKind::Enum(b)) => a.values.extend(b.values),
            (TypeKind::Union(a), TypeKind::Union(b)) => a.members.extend(b.members),
            _ => {}
        }
    }

    /// The type called `name`. Built-in scalars are not in the index.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&TypeDefinition> {
        self.types.get(name)
    }

    /// The fields of an object or interface type.
    #[must_use]
    pub fn fields(&self, type_name: &str) -> &[Positioned<FieldDefinition>] {
        match self.get(type_name).map(|t| &t.kind) {
            Some(TypeKind::Object(o)) => &o.fields,
            Some(TypeKind::Interface(i)) => &i.fields,
            _ => &[],
        }
    }

    /// The name of the root type for `op`, if the schema has one.
    #[must_use]
    pub fn root(&self, op: OperationKind) -> Option<&str> {
        match op {
            OperationKind::Query => self.query.as_deref(),
            OperationKind::Mutation => self.mutation.as_deref(),
        }
    }

    /// The field `name` on the root for `op`.
    #[must_use]
    pub fn root_field(&self, op: OperationKind, name: &str) -> Option<&FieldDefinition> {
        let root = self.root(op)?;
        self.fields(root)
            .iter()
            .map(|f| &f.node)
            .find(|f| f.name.node.as_str() == name)
    }
}

/// The named type under any list and non-null wrappers.
pub(crate) fn base_name(ty: &Type) -> &str {
    match &ty.base {
        BaseType::Named(name) => name.as_str(),
        BaseType::List(inner) => base_name(inner),
    }
}

/// The tools a schema exposes.
#[derive(Debug, Clone)]
pub struct McpSurface {
    tools: Vec<ToolDescriptor>,
}

impl McpSurface {
    /// Reads every `@mcp`-tagged root field of `sdl` (as printed by
    /// async-graphql's `Schema::sdl()`), queries first, in schema order.
    ///
    /// # Errors
    ///
    /// Any [`SurfaceError`]: the SDL does not parse, a tag is malformed, sits
    /// on a subscription or a non-root type, two roots tag the same name, or
    /// a tagged field cannot be called as a tool.
    pub fn from_sdl(sdl: &str) -> Result<Self, SurfaceError> {
        let index = SchemaIndex::parse(sdl)?;
        let mut tools = Vec::new();
        let mut seen = HashSet::new();
        let roots: Vec<(OperationKind, &str)> = [OperationKind::Query, OperationKind::Mutation]
            .into_iter()
            .filter_map(|op| index.root(op).map(|root| (op, root)))
            .collect();

        for &(op, root) in &roots {
            for field in index.fields(root) {
                let field = &field.node;
                let name = field.name.node.to_string();
                let tag = read_mcp_directive(&field.directives).map_err(|reason| {
                    SurfaceError::Directive {
                        field: name.clone(),
                        reason,
                    }
                })?;
                let Some(tag) = tag else { continue };
                if !seen.insert(name.clone()) {
                    return Err(SurfaceError::DuplicateTool { name });
                }
                tools.push(describe(&index, op, field, tag.scope, tag.writes)?);
            }
        }

        for type_name in &index.order {
            let on_root = roots.iter().any(|&(_, root)| root == type_name);
            if on_root {
                continue;
            }
            let on_subscription = index.subscription.as_deref() == Some(type_name.as_str());
            for field in index.fields(type_name) {
                if field
                    .node
                    .directives
                    .iter()
                    .any(|d| d.node.name.node.as_str() == crate::directive::DIRECTIVE_NAME)
                {
                    let field = field.node.name.node.to_string();
                    return Err(if on_subscription {
                        SurfaceError::TaggedSubscription { field }
                    } else {
                        SurfaceError::TaggedNonRoot {
                            type_name: type_name.clone(),
                            field,
                        }
                    });
                }
            }
        }
        Ok(Self { tools })
    }

    /// Every tool, queries first.
    #[must_use]
    pub fn tools(&self) -> &[ToolDescriptor] {
        &self.tools
    }

    /// The tool called `name`.
    #[must_use]
    pub fn tool(&self, name: &str) -> Option<&ToolDescriptor> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Marks each mutation `rule` accepts as destructive, and every other
    /// mutation as not. This crate knows no service's words for removal, so
    /// the service says which tools remove or throw something away (a scope,
    /// a list). A query is never destructive, whatever `rule` says.
    pub fn mark_destructive(&mut self, rule: impl Fn(&ToolDescriptor) -> bool) -> &mut Self {
        for tool in &mut self.tools {
            tool.destructive = tool.operation == OperationKind::Mutation && rule(tool);
        }
        self
    }
}

fn describe(
    index: &SchemaIndex,
    operation: OperationKind,
    field: &FieldDefinition,
    scope: String,
    writes: Option<String>,
) -> Result<ToolDescriptor, SurfaceError> {
    let name = field.name.node.to_string();
    let unexposable = |reason: String| SurfaceError::Unexposable {
        field: name.clone(),
        reason,
    };
    let arguments: Vec<ToolArgument> = field
        .arguments
        .iter()
        .map(|arg| {
            let arg = &arg.node;
            ToolArgument {
                name: arg.name.node.to_string(),
                graphql_type: arg.ty.node.to_string(),
                base_type: base_name(&arg.ty.node).to_owned(),
                required: !arg.ty.node.nullable && arg.default_value.is_none(),
            }
        })
        .collect();
    if arguments.iter().any(|a| a.name == MAX_BYTES_ARGUMENT) {
        return Err(unexposable(format!(
            "an argument is named `{MAX_BYTES_ARGUMENT}`, which every tool reserves"
        )));
    }
    let input_schema = field_input_schema(index, field).map_err(|e| unexposable(e.to_string()))?;
    let return_type = field.ty.node.to_string();
    let selection = default_selection_for(index, &return_type, operation);
    Ok(ToolDescriptor {
        description: field.description.as_ref().map(|d| d.node.clone()),
        name,
        scope,
        writes,
        operation,
        arguments,
        return_type,
        input_schema: Arc::new(input_schema),
        selection,
        destructive: false,
    })
}

#[cfg(test)]
#[path = "surface_tests.rs"]
mod tests;
