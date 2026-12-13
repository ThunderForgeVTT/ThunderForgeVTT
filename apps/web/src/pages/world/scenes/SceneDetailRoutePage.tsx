import { Navigate, useParams } from "react-router-dom";
import { SEO } from "@/components/seo/SEO";
import { useWorldFrame } from "@/layouts/world-frame/WorldFrameContext";
import { SceneDetailPage } from "@/pages/world/scenes/SceneDetailPage";
import type { SeoConfig } from "@/types/seo";

/**
 * Spec 022 (FR-001a): `/world/:id/scenes/:sceneId` — the per-scene detail
 * gateway every scene now has, mirroring the existing actor/lore/item
 * detail-route convention. GM sees full management (summary, import,
 * hidden, launch); everyone else sees the read-only summary+preview.
 *
 * Spec 105 US1: inside the world's frame, which gives it the world, the
 * reader's role, Play and the navigation.
 */
export default function SceneDetailRoutePage() {
  const { sceneId } = useParams();
  const { world, isGm } = useWorldFrame();

  const seo: SeoConfig = {
    title: `${world.name} — Scene`,
    description: "View and manage this scene.",
    canonicalPath: `/world/${world.id}/scenes/${sceneId ?? ""}`,
    noindex: true,
  };

  if (!sceneId) {
    return <Navigate to={`/world/${world.id}/scenes`} replace />;
  }

  return (
    <>
      <SEO {...seo} />
      <SceneDetailPage worldId={world.id} sceneId={sceneId} isGm={isGm} />
    </>
  );
}
