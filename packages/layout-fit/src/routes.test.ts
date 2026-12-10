import assert from "node:assert/strict";
import test from "node:test";
import { parseRoutes } from "./routes.ts";

const SOURCE = `
export function AppRoutes() {
  return (
    <Routes>
      <Route element={<Layout />}>
        <Route index element={<Navigate to="/home" />} />
        <Route path="/login" element={renderLazyPage(<Login />)} />
        <Route path="/signup" element={<Navigate to="/register" replace />} />
        <Route path="/admin" element={<Admin />}>
          <Route index element={null} />
          {SECTIONS.map((s) => (
            <Route key={s.id} path={s.to} element={null} />
          ))}
        </Route>
        <Route path="/world/:id" element={<World />}>
          <Route path="scenes" element={null} />
        </Route>
      </Route>
      <Route path="/world/:id/play" element={<Play />} />
    </Routes>
  );
}`;

test("reads every path, joining children onto parents", () => {
  const routes = parseRoutes(SOURCE);
  assert.deepEqual(
    routes.map((r) => [r.path, r.kind, r.parent ?? null]),
    [
      ["/login", "page", null],
      ["/signup", "redirect", null],
      ["/admin", "page", null],
      ["/admin/*", "dynamic", "/admin"],
      ["/world/:id", "page", null],
      ["/world/:id/scenes", "stream-child", "/world/:id"],
      ["/world/:id/play", "page", null],
    ],
  );
});

test("records the line of each route", () => {
  const login = parseRoutes(SOURCE).find((r) => r.path === "/login");
  assert.equal(login?.line, 7);
});
