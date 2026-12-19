/**
 * Spec 048: bringing a character in from a sheet. The browser reads the
 * file with the system's own reader and asks the server what it would
 * change; nothing is uploaded until the player accepts the review.
 *
 * Spec 118: or from a D&D Beyond link. The server downloads and reads the
 * sheet as a job; the page follows the job and shows the same review.
 */
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
} from "react";
import {
  Link,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import { getActor, updateActor } from "@/api/actors";
import {
  acceptDndBeyondImport,
  cancelDndBeyondImport,
  fetchActorDndBeyondImportJobs,
  fetchActorDndBeyondLink,
  fetchDndBeyondImportReview,
  startDndBeyondImport,
  type DndBeyondImportJob,
} from "@/api/dndBeyond";
import { FEATURE_DNDBEYOND_IMPORT } from "@/api/featureFlags";
import { redeemImportLink } from "@/pages/library/importLink";
import { useFeatureFlags } from "@/hooks/useFeatureFlag";
import {
  followDndBeyondImportJob,
  hasEnded,
} from "@/services/dndBeyondImportJobs";
import type { SheetCorrections, SheetImportPlan } from "@/api/sheetImport";
import { WorldAppearance } from "@/appearance/WorldAppearance";
import { SEO } from "@/components/seo/SEO";
import { Button } from "@thunderforge/ui/button/Button.tsx";
import { Card } from "@thunderforge/ui/card/Card.tsx";
import { Container } from "@thunderforge/ui/container/Container.tsx";
import { Field } from "@thunderforge/ui/field/Field.tsx";
import { Input } from "@thunderforge/ui/input.tsx";
import { Loader } from "@thunderforge/ui/loader/Loader.tsx";
import { useResetOnChange } from "@/hooks/useResetOnChange";
import { useSheetImport } from "@/hooks/useSheetImport";
import { mayEditActor } from "@/pages/world/actor/actorEditRight";
import { readSheet } from "@/pages/world/actor/systemSheetReaders";
import type { WorldActorRecord } from "@/types/actor";
import { ContentRow } from "./ContentRow";
import { DndBeyondLinkPanel } from "./DndBeyondLinkPanel";
import { JobProgress } from "./JobProgress";
import { PlaceholderDecisions } from "./PlaceholderDecisions";
import { ImportSummary } from "./ImportSummary";
import { summarizePlan, type ImportSummaryCounts } from "./importSummary";
import { ReplaceCharacterDialog } from "./ReplaceCharacterDialog";
import { replacementFor } from "./replacement";
import { PassageOut } from "@/pages/world/actor/CharacterPassage";
import { FieldRow } from "./FieldRow";
import { CrossChecks, KeptInPlayList, UnmappedList } from "./PlanNotes";
import { refusalProblem, SheetRefused, type Problem } from "./refusal";
import { contentToReview, filterFields, type FieldFilter } from "./rows";
import { recordStep } from "./telemetry";

/** Where the sheet came from: a file here, or a job on the server. */
type Source = { kind: "file"; file: File } | { kind: "job"; jobId: string };

/** What the person is reviewing: the reading, their corrections, the plan. */
interface Review {
  source: Source;
  reading: unknown;
  clearDescription: boolean;
  corrections: SheetCorrections;
  overwrite: string[];
  plan: SheetImportPlan;
}

type Step =
  | { kind: "pick" }
  | { kind: "reading" }
  | ({ kind: "review"; busy: boolean } & Review)
  | ({ kind: "applying"; sent: number } & Review);

const FILTERS: { id: FieldFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "uncertain", label: "Check this" },
  { id: "unread", label: "Not read" },
];

export default function SheetImportPage() {
  const { id: worldId = "", actorId = "" } = useParams();
  const navigate = useNavigate();
  const [actor, setActor] = useState<WorldActorRecord | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [step, setStep] = useState<Step>({ kind: "pick" });
  const [problem, setProblem] = useState<Problem | null>(null);
  const [filter, setFilter] = useState<FieldFilter>("all");
  const { preview, apply } = useSheetImport(actorId);
  const viewPath = `/world/${worldId}/actor/${actorId}/view`;
  const { flags } = useFeatureFlags();
  const fromDndBeyond = flags[FEATURE_DNDBEYOND_IMPORT] === true;
  const [search] = useSearchParams();
  const resync = search.get("resync") === "1";
  const linkToken = search.get("link");
  const [job, setJob] = useState<DndBeyondImportJob | null>(null);
  const [savedLink, setSavedLink] = useState<string | null>(null);
  // Spec 120 US6: the replacement question is open; then, once a
  // replacement is written, the passage plays before leaving.
  const [asking, setAsking] = useState(false);
  const [leaving, setLeaving] = useState<{
    state: {
      imported: ImportSummaryCounts;
      passage?: { from: string; to: string };
    };
  } | null>(null);
  // What a job's DONE should carry to the character page (set on accept).
  const pendingLeave = useRef<{
    imported: ImportSummaryCounts;
    passage?: { from: string; to: string };
  } | null>(null);
  const leaveForCharacter = useCallback(() => {
    if (leaving) navigate(viewPath, { state: leaving.state });
  }, [leaving, navigate, viewPath]);

  useResetOnChange(`${worldId}|${actorId}`, () => {
    setIsLoading(true);
    setStep({ kind: "pick" });
    setProblem(null);
    setFilter("all");
    setJob(null);
    setSavedLink(null);
    setAsking(false);
    setLeaving(null);
    pendingLeave.current = null;
  });

  // Spec 118: an open job on this character (started here before, or by an
  // assistant) is picked up; a resync starts one from the saved link.
  useEffect(() => {
    if (!fromDndBeyond) return;
    let live = true;
    void (async () => {
      const link = await fetchActorDndBeyondLink(actorId).catch(() => null);
      if (!live) return;
      setSavedLink(link);
      const open = (
        await fetchActorDndBeyondImportJobs(actorId).catch(() => [])
      ).find((j) => !hasEnded(j));
      if (!live) return;
      if (open) setJob(open);
      else if (resync && link) {
        startDndBeyondImport(actorId, null)
          .then((started) => live && setJob(started))
          .catch((err: unknown) => live && setProblem(refusalProblem(err)));
      }
    })();
    return () => {
      live = false;
    };
  }, [fromDndBeyond, actorId, resync]);

  // Spec 118 T037: an assistant's link onto this page is used once, here.
  useEffect(() => {
    if (!linkToken) return;
    let live = true;
    redeemImportLink(linkToken).catch(
      (err: unknown) => live && setProblem(refusalProblem(err)),
    );
    return () => {
      live = false;
    };
  }, [linkToken]);

  // The server moves the job; its state decides the step: its review, the
  // character once applied, or back to the start.
  const jobId = job?.id ?? null;
  useEffect(() => {
    if (jobId === null) return;
    let live = true;
    const stop = followDndBeyondImportJob(jobId, (next) => {
      if (!live) return;
      setJob(next);
      if (next.state === "READY_FOR_REVIEW") {
        fetchDndBeyondImportReview(next.id)
          .then(async (found) => {
            const plan = await preview(found.reading);
            if (!live) return;
            recordStep("read");
            setFilter("all");
            setStep({
              kind: "review",
              busy: false,
              source: { kind: "job", jobId: next.id },
              reading: found.reading,
              clearDescription: false,
              corrections: {},
              overwrite: [],
              plan,
            });
          })
          .catch((err: unknown) => live && setProblem(refusalProblem(err)));
      } else if (next.state === "DONE") {
        recordStep("applied");
        const carry = pendingLeave.current;
        pendingLeave.current = null;
        if (carry?.passage) setLeaving({ state: carry });
        else navigate(viewPath, carry ? { state: carry } : undefined);
      } else if (hasEnded(next)) {
        if (next.state === "FAILED") {
          recordStep("failed", next.reasonCode ?? undefined);
        }
        setStep({ kind: "pick" });
      }
    });
    return () => {
      live = false;
      stop();
    };
  }, [jobId, preview, navigate, viewPath]);

  useEffect(() => {
    recordStep("opened");
  }, [worldId, actorId]);

  useEffect(() => {
    let active = true;
    getActor(worldId, actorId)
      .then((found) => {
        if (active) setActor(found);
      })
      .catch(() => {
        if (active) setActor(null);
      })
      .finally(() => {
        if (active) setIsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [worldId, actorId]);

  if (isLoading) return <Loader fullScreen label="Loading actor" />;
  if (!actor || !mayEditActor(actor)) {
    return (
      <Container className="grid max-w-2xl gap-4 py-10">
        <p data-testid="sheet-import-refused">
          You may not bring a sheet onto this character.
        </p>
        <Link to={viewPath}>Back to the character</Link>
      </Container>
    );
  }

  const onFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    if (!file) return;
    setProblem(null);
    setStep({ kind: "reading" });
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const answer = await readSheet(actor.gameSystemId, bytes);
      if (!answer) {
        throw new Error("This game system cannot read a character sheet.");
      }
      if (!answer.recognised || answer.reading === undefined) {
        throw new SheetRefused(
          answer.error ?? "This is not a sheet we can read.",
          answer.code,
        );
      }
      const plan = await preview(answer.reading);
      recordStep("read");
      setFilter("all");
      setStep({
        kind: "review",
        busy: false,
        source: { kind: "file", file },
        reading: answer.reading,
        clearDescription: false,
        corrections: {},
        overwrite: [],
        plan,
      });
    } catch (err) {
      const problem = refusalProblem(err);
      recordStep("failed", problem.code);
      setProblem(problem);
      setStep({ kind: "pick" });
    }
  };

  /** A correction asks for the plan again; the server marks it CORRECTED. */
  const onCorrect = async (path: string, value: unknown) => {
    if (step.kind !== "review") return;
    const review: Review = step;
    const corrections = { ...review.corrections, [path]: value };
    setProblem(null);
    setStep({ ...review, kind: "review", busy: true });
    try {
      const plan = await preview(review.reading, corrections);
      const kept = new Set(plan.keptInPlay.map((row) => row.target));
      setStep({
        ...review,
        kind: "review",
        busy: false,
        corrections,
        overwrite: review.overwrite.filter((target) => kept.has(target)),
        plan,
      });
    } catch (err) {
      setProblem(refusalProblem(err));
      setStep({ ...review, kind: "review", busy: false });
    }
  };

  const onToggleKept = (target: string, on: boolean) => {
    if (step.kind !== "review") return;
    const rest = step.overwrite.filter((t) => t !== target);
    setStep({ ...step, overwrite: on ? [...rest, target] : rest });
  };

  /**
   * Accepting, or replacing (spec 120 US6). A replacement overwrites every
   * play value and clears the description; it is written exactly as an
   * import is, so the sheet history can roll it back.
   */
  const accept = async ({ replace }: { replace: boolean }) => {
    if (step.kind !== "review" || step.busy) return;
    const review: Review = step;
    const replacement = replacementFor(actor.label, review.plan);
    const overwrite = replace ? replacement.overwriteAll : review.overwrite;
    const clearDescription = replace || review.clearDescription;
    const carry = {
      imported: summarizePlan(review.plan, overwrite),
      ...(replace && replacement.sheetName
        ? { passage: { from: actor.label, to: replacement.sheetName } }
        : {}),
    };
    recordStep("reviewed");
    setProblem(null);
    setStep({ ...review, kind: "applying", sent: 0 });
    if (review.source.kind === "job") {
      try {
        // The job applies it; its state brings the page to the character.
        pendingLeave.current = carry;
        setJob(
          await acceptDndBeyondImport({
            jobId: review.source.jobId,
            planHash: review.plan.planHash,
            corrections: review.corrections,
            overwritePlayState: overwrite,
            clearDescription,
          }),
        );
      } catch (err) {
        pendingLeave.current = null;
        const problem = refusalProblem(err);
        recordStep("failed", problem.code);
        setProblem(problem);
        setStep({ ...review, kind: "review", busy: false });
      } finally {
        setAsking(false);
      }
      return;
    }
    const file = review.source.file;
    try {
      await apply({
        file,
        corrections: review.corrections,
        overwritePlayState: overwrite,
        planHash: review.plan.planHash,
        onProgress: (sent, total) =>
          setStep({
            ...review,
            kind: "applying",
            sent: total > 0 ? Math.round((sent / total) * 100) : 0,
          }),
      });
      // A file's apply has no description switch (spec 120 research R10):
      // the description is cleared straight after. The import's snapshot
      // was taken before the apply, so a rollback restores it as well.
      if (replace && actor.description?.trim()) {
        const fresh = await getActor(worldId, actorId).catch(() => null);
        await updateActor({
          actorId,
          label: fresh?.label ?? replacement.sheetName ?? actor.label,
          isNpc: fresh?.isNpc ?? actor.isNpc,
          description: "",
        }).catch(() => undefined);
      }
      recordStep("applied");
      setAsking(false);
      if (carry.passage) setLeaving({ state: carry });
      else navigate(viewPath, { state: carry });
    } catch (err) {
      const problem = refusalProblem(err);
      recordStep("failed", problem.code);
      setProblem(problem);
      setAsking(false);
      setStep({ ...review, kind: "review", busy: false });
    }
  };

  /** Accept asks first when the sheet names a different character. */
  const onAccept = () => {
    if (step.kind !== "review" || step.busy) return;
    if (replacementFor(actor.label, step.plan).ask) {
      setAsking(true);
      return;
    }
    void accept({ replace: false });
  };

  const onDecline = () => {
    recordStep("declined");
    if (job !== null && !hasEnded(job)) {
      void cancelDndBeyondImport(job.id).catch(() => undefined);
    }
    navigate(viewPath);
  };

  const onStartLink = (link: string) => {
    setProblem(null);
    startDndBeyondImport(actorId, link)
      .then(setJob)
      .catch((err: unknown) => setProblem(refusalProblem(err)));
  };

  const onCancelJob = () => {
    if (job === null) return;
    cancelDndBeyondImport(job.id)
      .then(setJob)
      .catch((err: unknown) => setProblem(refusalProblem(err)));
  };

  const jobRunning = job !== null && !hasEnded(job);

  const review =
    step.kind === "review" || step.kind === "applying" ? step : null;
  const plan = review?.plan ?? null;
  const content = contentToReview(
    plan?.content ?? [],
    plan?.isReimport ?? false,
  );
  const locked =
    step.kind === "applying" || (step.kind === "review" && step.busy);

  return (
    <WorldAppearance worldId={worldId}>
      <SEO
        title={`Bring in a sheet · ${actor.label}`}
        description="Bring a character in from a sheet."
      />
      <Container
        className="grid max-w-2xl gap-6 py-10"
        data-testid="sheet-import-page"
      >
        <header className="grid gap-1">
          <h1 className="text-2xl font-semibold">Bring in a sheet</h1>
          <p className="text-sm text-muted-foreground">
            Onto {actor.label}. Nothing changes until you accept what the sheet
            will write.
          </p>
        </header>

        {problem ? (
          <p
            role="alert"
            className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
            data-testid="sheet-import-problem"
            data-code={problem.code}
          >
            {problem.text}
          </p>
        ) : null}

        {(step.kind === "pick" || step.kind === "reading") && !jobRunning ? (
          <Card className="grid gap-3 p-4">
            <Field label="Character sheet (PDF)" htmlFor="sheet-import-file">
              <Input
                id="sheet-import-file"
                type="file"
                accept="application/pdf,.pdf"
                disabled={step.kind === "reading"}
                onChange={(event) => void onFile(event)}
                data-testid="sheet-import-file"
              />
            </Field>
            {step.kind === "reading" ? (
              <p className="text-sm" data-testid="sheet-import-reading">
                Reading the sheet…
              </p>
            ) : null}
          </Card>
        ) : null}

        {fromDndBeyond && job !== null && step.kind !== "review" ? (
          <JobProgress job={job} onCancel={onCancelJob} />
        ) : null}
        {fromDndBeyond && step.kind === "pick" && !jobRunning ? (
          <DndBeyondLinkPanel
            key={savedLink ?? ""}
            initialLink={savedLink}
            disabled={false}
            onStart={onStartLink}
          />
        ) : null}

        {plan ? (
          <>
            <ImportSummary
              summary={summarizePlan(plan, review?.overwrite ?? [])}
            />
            <Card className="grid gap-2 p-4">
              <h2 className="font-semibold">
                {plan.isReimport ? "What changes" : "What the sheet writes"}
              </h2>
              <div
                className="flex flex-wrap gap-1"
                role="group"
                aria-label="Show"
                data-testid="sheet-import-filters"
              >
                {FILTERS.map(({ id, label }) => (
                  <Button
                    key={id}
                    size="sm"
                    variant={filter === id ? "secondary" : "ghost"}
                    aria-pressed={filter === id}
                    onClick={() => setFilter(id)}
                    data-testid={`sheet-import-filter-${id}`}
                  >
                    {label}
                  </Button>
                ))}
              </div>
              <ul className="grid" data-testid="sheet-import-fields">
                {filterFields(plan.fields, filter).map((field) => (
                  <FieldRow
                    key={`${field.path}->${field.target}`}
                    field={field}
                    disabled={locked}
                    onCorrect={(path, value) => void onCorrect(path, value)}
                  />
                ))}
              </ul>
            </Card>
            <CrossChecks checks={plan.crossChecks} />
            <KeptInPlayList
              kept={plan.keptInPlay}
              overwrite={review?.overwrite ?? []}
              onToggle={onToggleKept}
              disabled={locked}
            />
            {content.shown.length > 0 || content.unchanged > 0 ? (
              <Card className="grid gap-2 p-4">
                <h2 className="font-semibold">Spells, features and items</h2>
                <ul className="grid" data-testid="sheet-import-content">
                  {content.shown.map((change) => (
                    <ContentRow
                      key={`${change.kind}:${change.name}`}
                      change={change}
                    />
                  ))}
                </ul>
                {content.unchanged > 0 ? (
                  <p
                    className="text-sm text-muted-foreground"
                    data-testid="sheet-import-content-unchanged"
                  >
                    {content.unchanged === 1
                      ? "1 more is on the character already, unchanged."
                      : `${content.unchanged} more are on the character already, unchanged.`}
                  </p>
                ) : null}
              </Card>
            ) : null}
            <UnmappedList unmapped={plan.unmapped} />
            {review ? (
              <PlaceholderDecisions
                label={actor.label}
                description={actor.description}
                clear={review.clearDescription}
                disabled={locked}
                offerClear={review.source.kind === "job"}
                onName={(name) => void onCorrect("identity.name", name)}
                onClear={(clear) =>
                  step.kind === "review" &&
                  setStep({ ...step, clearDescription: clear })
                }
              />
            ) : null}
            <div className="flex flex-wrap items-center gap-2">
              <Button
                onClick={onAccept}
                disabled={locked}
                data-testid="sheet-import-accept"
              >
                {step.kind === "applying"
                  ? review?.source.kind === "job"
                    ? "Writing the character…"
                    : `Uploading… ${step.sent}%`
                  : "Accept"}
              </Button>
              <Button
                variant="ghost"
                onClick={onDecline}
                disabled={step.kind === "applying"}
                data-testid="sheet-import-decline"
              >
                Decline
              </Button>
            </div>
          </>
        ) : null}
        {asking && review ? (
          <ReplaceCharacterDialog
            oldName={actor.label}
            newName={replacementFor(actor.label, review.plan).sheetName ?? ""}
            busy={step.kind === "applying"}
            onReplace={() => void accept({ replace: true })}
            onCancel={() => setAsking(false)}
          />
        ) : null}
        {leaving?.state.passage ? (
          <PassageOut
            name={leaving.state.passage.from}
            onDone={leaveForCharacter}
          />
        ) : null}
      </Container>
    </WorldAppearance>
  );
}
