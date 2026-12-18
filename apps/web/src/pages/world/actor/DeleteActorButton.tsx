/**
 * Spec 118 US6 (FR-070): the Game Master deletes a character, after a
 * confirmation that names it and says what goes with it. Nobody else is
 * offered this; the server refuses anyone else anyway.
 */
import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { postGraphQL } from "@/api/graphqlClient";

export async function deleteActor(actorId: string): Promise<boolean> {
  const data = await postGraphQL<{ deleteActor: boolean }>(
    `mutation DeleteActor($actorId: UUID!) { deleteActor(actorId: $actorId) }`,
    { actorId },
  );
  return data.deleteActor;
}

export function DeleteActorButton({
  worldId,
  actor,
}: {
  worldId: string;
  actor: { id: string; label: string };
}) {
  const { id: actorId, label } = actor;
  const navigate = useNavigate();
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const onDelete = async () => {
    if (
      !window.confirm(
        `Delete ${label}? Its tokens, inventory, abilities and import history go with it. A player's kept sheet files stay on their account. This cannot be undone.`,
      )
    ) {
      return;
    }
    setBusy(true);
    setProblem(null);
    try {
      await deleteActor(actorId);
      navigate(`/world/${worldId}`);
    } catch (e) {
      setProblem(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        variant="danger"
        disabled={busy}
        onClick={() => void onDelete()}
        data-testid="actor-delete"
      >
        Delete
      </Button>
      {problem ? (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      ) : null}
    </>
  );
}
