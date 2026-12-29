/**
 * Spec 115 US4: the guided setups, as data (research R10). A definition says
 * which settings each step asks for and why; `GuidedSetup` draws any of
 * them, with the same fields and rules as the first-run wizard and the
 * settings rows (FR-022).
 */

export interface GuidedPreset {
  id: string;
  label: string;
  /** Values the preset fills in. The operator can still change each. */
  values: Readonly<Record<string, string>>;
  /** Anything the operator must know about this provider. */
  note?: string;
}

export interface GuidedStep {
  id: string;
  title: string;
  /** One sentence: why this is asked (FR-019). */
  why: string;
  keys: readonly string[];
  presets?: readonly GuidedPreset[];
}

export type GuidedTest = "mail" | "storage";

export interface GuidedSetupDefinition {
  id: string;
  title: string;
  /** The admin section the setup is opened from. */
  section: string;
  steps: readonly GuidedStep[];
  test?: GuidedTest;
  /** Written with the rest at Apply, and shown in the review. */
  alsoSets?: Readonly<Record<string, string>>;
  /** What the instance now does, after Apply (FR-021). */
  summary: (values: Readonly<Record<string, string>>) => string;
}

const MAIL_PRESETS: readonly GuidedPreset[] = [
  {
    id: "gmail",
    label: "Gmail or Google Workspace",
    values: {
      "mail.host": "smtp.gmail.com",
      "mail.port": "587",
      "mail.security": "starttls",
    },
    note: "Google needs an app password here, not the account's own password.",
  },
  {
    id: "microsoft",
    label: "Outlook or Microsoft 365",
    values: {
      "mail.host": "smtp.office365.com",
      "mail.port": "587",
      "mail.security": "starttls",
    },
  },
  {
    id: "fastmail",
    label: "Fastmail",
    values: {
      "mail.host": "smtp.fastmail.com",
      "mail.port": "465",
      "mail.security": "implicit",
    },
    note: "Fastmail needs an app password here.",
  },
  {
    id: "mailgun",
    label: "Mailgun",
    values: {
      "mail.host": "smtp.mailgun.org",
      "mail.port": "587",
      "mail.security": "starttls",
    },
  },
  {
    id: "sendgrid",
    label: "SendGrid",
    values: {
      "mail.host": "smtp.sendgrid.net",
      "mail.port": "587",
      "mail.security": "starttls",
      "mail.username": "apikey",
    },
    note: "The user name is the word apikey; the password is the API key.",
  },
  {
    id: "postmark",
    label: "Postmark",
    values: {
      "mail.host": "smtp.postmarkapp.com",
      "mail.port": "587",
      "mail.security": "starttls",
    },
    note: "Postmark uses the server token as both user name and password.",
  },
  {
    id: "local",
    label: "A mail server on this machine or network",
    values: {
      "mail.host": "localhost",
      "mail.port": "25",
      "mail.security": "none",
    },
  },
  { id: "other", label: "Something else", values: {} },
];

function plural(n: string | undefined, one: string, many: string): string {
  return n === "1" ? `1 ${one}` : `${n ?? "?"} ${many}`;
}

export const MAIL_SETUP: GuidedSetupDefinition = {
  id: "mail",
  title: "Set up mail",
  section: "mail",
  steps: [
    {
      id: "server",
      title: "Your mail provider",
      why: "Which server sends this instance's mail. Pick your provider to fill in its address, or enter your own.",
      keys: ["mail.host", "mail.port", "mail.security"],
      presets: MAIL_PRESETS,
    },
    {
      id: "sign-in",
      title: "Sign in to it",
      why: "The account this instance signs in to the mail server with. The password is stored encrypted and never shown again.",
      keys: ["mail.username", "mail.password"],
    },
    {
      id: "sender",
      title: "Who mail comes from",
      why: "The address and name people see on every message this instance sends.",
      keys: ["mail.from_address", "mail.from_name"],
    },
  ],
  test: "mail",
  alsoSets: { "mail.enabled": "true" },
  summary: (values) => {
    const from = values["mail.from_name"]
      ? `${values["mail.from_name"]} <${values["mail.from_address"]}>`
      : values["mail.from_address"];
    return `Mail is on. Messages go through ${values["mail.host"]}, port ${values["mail.port"]}, from ${from}.`;
  },
};

export const STORAGE_SETUP: GuidedSetupDefinition = {
  id: "storage",
  title: "Set up file storage",
  section: "storage",
  steps: [
    {
      id: "where",
      title: "Where files are kept",
      why: "The address of the object store (S3, RustFS, MinIO and the like) that holds maps, portraits and uploads.",
      keys: ["storage.endpoint", "storage.region"],
    },
    {
      id: "bucket",
      title: "The bucket",
      why: "The bucket in that store this instance writes to. It is created if it does not exist yet.",
      keys: ["storage.bucket"],
    },
    {
      id: "keys",
      title: "The keys",
      why: "The access key and secret this instance signs in to the store with. The secret is stored encrypted and never shown again.",
      keys: ["storage.access_key", "storage.secret_key"],
    },
  ],
  test: "storage",
  summary: (values) =>
    `Files are kept in the bucket ${values["storage.bucket"]} at ${values["storage.endpoint"]}.`,
};

export const IMAGE_GENERATION_SETUP: GuidedSetupDefinition = {
  id: "image-generation",
  title: "Set up image generation",
  section: "image-generation",
  steps: [
    {
      id: "switch",
      title: "Turn it on",
      why: "Whether people on this instance can make pictures. Off keeps every picture already made.",
      keys: ["feature.image_generation"],
    },
    {
      id: "references",
      title: "Consistent pictures",
      why: "Whether people may keep approved reference pictures of their characters and locations, and paint new pictures from them. It does nothing while image generation is off. Off keeps the ones already approved.",
      keys: ["feature.picture_references"],
    },
    {
      id: "limits",
      title: "How many pictures a day",
      why: "How many pictures each person, and the whole instance, may make in a day. 0 stops new pictures without turning the feature off.",
      keys: ["imagegen.daily_per_user", "imagegen.daily_per_instance"],
    },
    {
      id: "waiting",
      title: "Waiting",
      why: "How many pictures one person can wait on at once, and how long a picture may take before it is given up.",
      keys: ["imagegen.max_in_flight_per_user", "imagegen.timeout_seconds"],
    },
    {
      id: "refused",
      title: "What is refused",
      why: "Words or phrases, one per line, that a picture's description may not contain. Leave it empty to refuse none.",
      keys: ["imagegen.refused_terms"],
    },
  ],
  summary: (values) =>
    values["feature.image_generation"] === "true"
      ? `Image generation is on. Each person can make ${plural(values["imagegen.daily_per_user"], "picture", "pictures")} a day, and the instance at most ${plural(values["imagegen.daily_per_instance"], "picture", "pictures")}.`
      : "Image generation is off. Its settings are kept for when it is turned on.",
};

export const GUIDED_SETUPS: Readonly<Record<string, GuidedSetupDefinition>> = {
  [MAIL_SETUP.id]: MAIL_SETUP,
  [STORAGE_SETUP.id]: STORAGE_SETUP,
  [IMAGE_GENERATION_SETUP.id]: IMAGE_GENERATION_SETUP,
};

/** The address that opens a guided setup in its section. */
export function guidedSetupHref(id: string): string | null {
  const definition = GUIDED_SETUPS[id];
  return definition ? `/admin/${definition.section}?guided=${id}` : null;
}
