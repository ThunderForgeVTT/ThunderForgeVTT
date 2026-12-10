import { Separator } from "../separator";
import { cn } from "../utils";

export interface RuneDividerProps {
  label?: string;
  className?: string;
}

export function RuneDivider({
  label = "Arcane sigils",
  className,
}: RuneDividerProps) {
  return (
    <div className={cn("flex items-center gap-3", className)}>
      <Separator className="flex-1" />
      <span className="max-w-[80%] min-w-0 text-center text-xs [overflow-wrap:anywhere] font-medium tracking-widest text-muted-foreground uppercase">
        {label}
      </span>
      <Separator className="flex-1" />
    </div>
  );
}
