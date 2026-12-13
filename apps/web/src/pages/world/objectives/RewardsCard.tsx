import { useEffect, useState } from "react";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { getWorldItems } from "@/api/items";
import {
  addPlannedReward,
  getRewardUnits,
  removePlannedReward,
  revokeRewardGrant,
} from "@/api/rewards";
import type { ObjectiveRecord } from "@/types/objectives";
import {
  describeReward,
  type PlannedRewardRecord,
  type RewardKind,
  type RewardUnitRecord,
} from "@/types/rewards";
import { GrantDialog } from "./GrantDialog";

const KIND_WORDS: Record<RewardKind, string> = {
  ITEM: "An item",
  CURRENCY: "Currency",
  ADVANCEMENT: "Advancement",
  BOON: "A boon",
  TEXT: "Written",
};

const selectClass =
  "h-9 rounded-md border border-input bg-background px-2 text-sm";

/**
 * Spec 106 US4: an objective's rewards. A player sees what they were given
 * and anything the Game Master marked known; the Game Master plans, grants
 * and takes back. Currency and advancement are offered only where the
 * world's game system declares them (FR-018).
 */
export function RewardsCard({
  worldId,
  objective,
  isGm,
  run,
  onChanged,
}: {
  worldId: string;
  objective: ObjectiveRecord;
  isGm: boolean;
  run: (work: () => Promise<unknown>) => Promise<void>;
  onChanged: () => void;
}) {
  const [units, setUnits] = useState<RewardUnitRecord[]>([]);
  const [items, setItems] = useState<{ id: string; name: string }[]>([]);
  const [granting, setGranting] = useState<PlannedRewardRecord | null>(null);
  const [kind, setKind] = useState<RewardKind>("TEXT");
  const [itemId, setItemId] = useState("");
  const [unit, setUnit] = useState("");
  const [amount, setAmount] = useState("1");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [known, setKnown] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (!isGm) return;
    let active = true;
    getRewardUnits(worldId)
      .then((rows) => active && setUnits(rows))
      .catch(() => undefined);
    getWorldItems(worldId)
      .then((rows) => active && setItems(rows))
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [worldId, isGm]);

  const kinds: RewardKind[] = [
    "ITEM",
    ...(units.some((u) => u.kind === "CURRENCY") ? ["CURRENCY" as const] : []),
    ...(units.some((u) => u.kind === "ADVANCEMENT")
      ? ["ADVANCEMENT" as const]
      : []),
    "BOON",
    "TEXT",
  ];
  const unitChoices = units.filter((u) => u.kind === kind);

  if (!isGm && objective.rewards.length === 0 && objective.grants.length === 0)
    return null;

  return (
    <section
      className="grid gap-3"
      aria-labelledby="objective-rewards"
      data-testid="objective-rewards"
    >
      <h3 id="objective-rewards" className="font-semibold">
        Rewards
      </h3>
      {objective.rewards.length > 0 ? (
        <ul className="grid gap-2" data-testid="planned-rewards">
          {objective.rewards.map((r) => (
            <li
              key={r.id}
              className="flex flex-wrap items-center gap-2 text-sm"
              data-testid={`planned-reward-${r.id}`}
            >
              <span className="font-medium">{describeReward(r)}</span>
              {r.kind === "BOON" && r.body ? (
                <span className="text-muted-foreground">{r.body}</span>
              ) : null}
              {isGm ? (
                <>
                  <span className="text-muted-foreground">
                    {r.granted
                      ? "Granted"
                      : r.known
                        ? "Known to players"
                        : "Hidden"}
                  </span>
                  {!r.granted ? (
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => setGranting(r)}
                      data-testid={`planned-reward-grant-${r.id}`}
                    >
                      Grant…
                    </Button>
                  ) : null}
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => void run(() => removePlannedReward(r.id))}
                    data-testid={`planned-reward-remove-${r.id}`}
                  >
                    Remove
                  </Button>
                </>
              ) : (
                <span className="text-muted-foreground">On offer</span>
              )}
            </li>
          ))}
        </ul>
      ) : null}
      {granting ? (
        <GrantDialog
          worldId={worldId}
          objective={objective}
          reward={granting}
          onCancel={() => setGranting(null)}
          onDone={() => {
            setGranting(null);
            onChanged();
          }}
        />
      ) : null}

      {objective.grants.length > 0 ? (
        <ul className="grid gap-2" data-testid="reward-grants">
          {objective.grants.map((g) => (
            <li
              key={g.id}
              className="grid gap-1 rounded-lg border border-border p-2 text-sm"
              data-testid={`reward-grant-${g.id}`}
            >
              <span>
                <span className="font-medium">{describeReward(g)}</span>
                {g.share === "SHARED" ? ", shared" : ""}
                {g.revokedAt ? " — taken back" : ""}
              </span>
              <span className="text-muted-foreground">
                {g.receipts
                  .map((r) =>
                    r.amount > 0 && g.kind !== "BOON" && g.kind !== "TEXT"
                      ? `${r.actorLabel} (${r.amount})`
                      : r.actorLabel,
                  )
                  .join(", ")}
              </span>
              {isGm && !g.revokedAt ? (
                <Button
                  size="sm"
                  variant="ghost"
                  className="justify-self-start"
                  onClick={() =>
                    void run(async () => {
                      const back = await revokeRewardGrant(g.id);
                      const short = back.receipts.filter(
                        (r) => r.shortfall > 0,
                      );
                      setNotice(
                        short.length > 0
                          ? `Could not take back ${short
                              .map(
                                (r) =>
                                  `${r.shortfall} of ${r.amount} from ${r.actorLabel}`,
                              )
                              .join(", ")}: it is no longer theirs.`
                          : "Taken back.",
                      );
                      onChanged();
                    })
                  }
                  data-testid={`reward-grant-revoke-${g.id}`}
                >
                  Take back
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {notice ? (
        <p role="status" className="text-sm" data-testid="reward-notice">
          {notice}
        </p>
      ) : null}

      {isGm ? (
        <form
          className="grid gap-2 rounded-xl border border-border p-3"
          data-testid="planned-reward-new"
          onSubmit={(event) => {
            event.preventDefault();
            void run(async () => {
              const next = await addPlannedReward(objective.id, {
                kind,
                itemId: kind === "ITEM" ? itemId || null : null,
                unit:
                  kind === "CURRENCY" || kind === "ADVANCEMENT"
                    ? unit || unitChoices[0]?.id || null
                    : null,
                amount:
                  kind === "ITEM" ||
                  kind === "CURRENCY" ||
                  kind === "ADVANCEMENT"
                    ? Number(amount)
                    : null,
                title: kind === "BOON" ? title : null,
                body: kind === "BOON" || kind === "TEXT" ? body : null,
                known,
              });
              setTitle("");
              setBody("");
              return next;
            });
          }}
        >
          <div className="flex flex-wrap gap-2">
            <select
              className={selectClass}
              value={kind}
              onChange={(e) => {
                setKind(e.target.value as RewardKind);
                setUnit("");
              }}
              aria-label="Kind of reward"
              data-testid="planned-reward-kind"
            >
              {kinds.map((k) => (
                <option key={k} value={k}>
                  {KIND_WORDS[k]}
                </option>
              ))}
            </select>
            {kind === "ITEM" ? (
              <select
                className={selectClass}
                value={itemId}
                onChange={(e) => setItemId(e.target.value)}
                aria-label="Item"
                data-testid="planned-reward-item"
              >
                <option value="">Choose an item</option>
                {items.map((i) => (
                  <option key={i.id} value={i.id}>
                    {i.name}
                  </option>
                ))}
              </select>
            ) : null}
            {kind === "CURRENCY" || kind === "ADVANCEMENT" ? (
              <select
                className={selectClass}
                value={unit || unitChoices[0]?.id || ""}
                onChange={(e) => setUnit(e.target.value)}
                aria-label="Unit"
                data-testid="planned-reward-unit"
              >
                {unitChoices.map((u) => (
                  <option key={u.id} value={u.id}>
                    {u.label}
                  </option>
                ))}
              </select>
            ) : null}
            {kind === "ITEM" ||
            kind === "CURRENCY" ||
            kind === "ADVANCEMENT" ? (
              <Input
                type="number"
                min={1}
                className="w-24"
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
                aria-label="Amount"
                data-testid="planned-reward-amount"
              />
            ) : null}
            {kind === "BOON" ? (
              <Input
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="The boon's name"
                aria-label="Boon name"
                data-testid="planned-reward-title"
              />
            ) : null}
          </div>
          {kind === "BOON" || kind === "TEXT" ? (
            <Input
              value={body}
              onChange={(e) => setBody(e.target.value)}
              placeholder={kind === "BOON" ? "What it does" : "What is given"}
              aria-label="Reward text"
              data-testid="planned-reward-body"
            />
          ) : null}
          <div className="flex flex-wrap items-center gap-4 text-sm">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={known}
                onChange={(e) => setKnown(e.target.checked)}
                data-testid="planned-reward-known"
              />
              Players know it is on offer
            </label>
            <Button type="submit" size="sm" data-testid="planned-reward-add">
              Plan reward
            </Button>
          </div>
        </form>
      ) : null}
    </section>
  );
}
