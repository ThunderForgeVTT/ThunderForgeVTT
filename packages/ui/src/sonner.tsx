"use client";

import { useTheme } from "next-themes";
import { Toaster as Sonner, type ToasterProps } from "sonner";
import {
  CircleCheckIcon,
  InfoIcon,
  TriangleAlertIcon,
  OctagonXIcon,
  Loader2Icon,
} from "lucide-react";

const Toaster = ({ ...props }: ToasterProps) => {
  const { theme = "system" } = useTheme();

  return (
    <Sonner
      theme={theme as ToasterProps["theme"]}
      // Below 600px sonner makes its list `width: 100%` and then offsets it,
      // running it 16px past the edge (spec 104); between its offsets it
      // needs no width of its own.
      className="toaster group max-[600px]:!w-auto"
      icons={{
        success: <CircleCheckIcon className="size-4" />,
        info: <InfoIcon className="size-4" />,
        warning: <TriangleAlertIcon className="size-4" />,
        error: <OctagonXIcon className="size-4" />,
        loading: <Loader2Icon className="size-4 animate-spin" />,
      }}
      style={
        {
          "--normal-bg": "var(--popover)",
          "--normal-text": "var(--popover-foreground)",
          "--normal-border": "var(--border)",
          "--border-radius": "var(--radius)",
        } as React.CSSProperties
      }
      toastOptions={{
        classNames: {
          toast: "cn-toast",
          // A long action label wraps inside the toast instead of running
          // past the screen (spec 104).
          actionButton:
            "!h-auto !min-h-6 !max-w-full !whitespace-normal ![overflow-wrap:anywhere]",
          cancelButton:
            "!h-auto !min-h-6 !max-w-full !whitespace-normal ![overflow-wrap:anywhere]",
        },
      }}
      {...props}
    />
  );
};

export { Toaster };
