/**
 * Spec 118 US1: start an import from a D&D Beyond character link. The
 * parent keys it on the saved link, so a link that arrives later fills it. Without a
 * username on Connections there is nothing to download from, so the panel
 * says where to add one instead.
 */
import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { DndBeyondExportSteps } from "./DndBeyondExportSteps";
import { Input } from "@thunderforge/ui/input.tsx";
import { fetchDndBeyondConnection } from "@/api/dndBeyond";
import { connectionsHref } from "@/pages/user/connections/kinds";

const LINK = /^(https?:\/\/)?(www\.)?dndbeyond\.com\/(characters|profile)\//i;

export function DndBeyondLinkPanel({
  initialLink,
  disabled,
  onStart,
}: {
  initialLink: string | null;
  disabled: boolean;
  onStart: (link: string) => void;
}) {
  const [username, setUsername] = useState<string | null | undefined>(
    undefined,
  );
  const [link, setLink] = useState(initialLink ?? "");

  useEffect(() => {
    let live = true;
    fetchDndBeyondConnection()
      .then((c) => live && setUsername(c.username))
      .catch(() => live && setUsername(null));
    return () => {
      live = false;
    };
  }, []);

  if (username === undefined) return null;
  if (username === null) {
    return (
      <Card className="grid gap-2 p-4" data-testid="dndbeyond-no-username">
        <h2 className="font-semibold">From D&amp;D Beyond</h2>
        <p className="text-sm">
          Add your D&amp;D Beyond username on{" "}
          <Link
            className="underline"
            to={connectionsHref({ anchor: "dndbeyond" })}
          >
            Connections
          </Link>{" "}
          to bring a character in from its link.
        </p>
      </Card>
    );
  }

  const ok = LINK.test(link.trim());
  return (
    <Card className="grid gap-3 p-4" data-testid="dndbeyond-link-panel">
      <h2 className="font-semibold">From D&amp;D Beyond</h2>
      <DndBeyondExportSteps />
      <Field label="Character link" htmlFor="dndbeyond-link">
        <Input
          id="dndbeyond-link"
          inputMode="url"
          autoComplete="off"
          placeholder="https://www.dndbeyond.com/characters/…"
          value={link}
          disabled={disabled}
          onChange={(e) => setLink(e.target.value)}
          data-testid="dndbeyond-link"
        />
      </Field>
      <Button
        className="min-h-11 justify-self-start"
        disabled={disabled || !ok}
        onClick={() => onStart(link.trim())}
        data-testid="dndbeyond-link-start"
      >
        Download the sheet
      </Button>
    </Card>
  );
}
