import type { SVGProps } from "react";
import {
  ArrowLeft,
  Cable,
  Check,
  Compass,
  Copy,
  Crosshair,
  Crown,
  Feather,
  Flame,
  Globe,
  Image,
  Link as LinkIcon,
  Map as MapIcon,
  Moon,
  MousePointer2,
  Package,
  Settings as SettingsIcon,
  Shapes,
  Shield,
  Skull,
  Sparkles,
  Sun,
  Trash2,
  Users,
  Wand2,
  WandSparkles,
  Zap,
} from "lucide-react";
import { cn } from "../utils";

export type FantasyIconName =
  | "actors"
  | "arrow-left"
  | "check"
  | "compass"
  /** Two plugs joined: the account's Connections (spec 114, owner 2026-12-17). */
  | "connections"
  | "copy"
  | "crown"
  | "inventory"
  | "link"
  /** The target reticle on "look at this creature" (owner decision 2026-09-15). */
  | "locate"
  | "map"
  | "moon"
  | "quill"
  | "rune"
  | "scene"
  | "select"
  | "settings"
  | "shield"
  | "skull"
  | "spark"
  | "spells"
  | "sun"
  | "tokens"
  | "torch"
  | "trash"
  | "wand"
  | "worlds";

type IconTone = "default" | "gold" | "violet" | "forest" | "ember";

export interface FantasyIconProps extends Omit<
  SVGProps<SVGSVGElement>,
  "name"
> {
  name: FantasyIconName;
  size?: number;
  tone?: IconTone;
}

const ICON_MAP: Record<
  FantasyIconName,
  React.ComponentType<SVGProps<SVGSVGElement>>
> = {
  actors: Users,
  "arrow-left": ArrowLeft,
  check: Check,
  compass: Compass,
  connections: Cable,
  copy: Copy,
  crown: Crown,
  inventory: Package,
  link: LinkIcon,
  locate: Crosshair,
  map: MapIcon,
  moon: Moon,
  quill: Feather,
  rune: Sparkles,
  scene: Image,
  select: MousePointer2,
  settings: SettingsIcon,
  shield: Shield,
  skull: Skull,
  spark: Zap,
  spells: WandSparkles,
  sun: Sun,
  tokens: Shapes,
  torch: Flame,
  trash: Trash2,
  wand: Wand2,
  worlds: Globe,
};

const TONE_CLASSES: Record<IconTone, string> = {
  default: "text-foreground",
  gold: "text-primary",
  violet: "text-primary",
  forest: "text-muted-foreground",
  ember: "text-destructive",
};

export function FantasyIcon({
  name,
  size = 18,
  tone = "default",
  className,
  ...props
}: FantasyIconProps) {
  const Icon = ICON_MAP[name] ?? Sparkles;

  return (
    <Icon
      width={size}
      height={size}
      className={cn(TONE_CLASSES[tone], className)}
      aria-hidden="true"
      {...props}
    />
  );
}
