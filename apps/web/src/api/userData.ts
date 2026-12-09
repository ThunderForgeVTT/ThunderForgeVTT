import { API_BASE, readJson, withCsrf } from "@/api/http";
import type { UserDataDeleteResponse } from "@/types/auth";

/** A person's own data: take a copy of it, or delete it. */

export async function exportUserData(
  format: "json" | "zip" = "json",
): Promise<Blob> {
  const response = await fetch(
    `${API_BASE}/user/data/export?format=${format}`,
    {
      credentials: "same-origin",
    },
  );

  if (!response.ok) {
    const payload = await readJson<{ message?: string }>(response);
    throw new Error(payload?.message || "Export request failed");
  }

  return response.blob();
}

export async function deleteUserData(): Promise<UserDataDeleteResponse> {
  const response = await fetch(`${API_BASE}/user/data`, {
    method: "DELETE",
    credentials: "same-origin",
    headers: withCsrf({
      "Content-Type": "application/json",
    }),
  });
  const payload = await readJson<UserDataDeleteResponse>(response);

  if (!response.ok || !payload) {
    throw new Error(payload?.message || "Delete request failed");
  }

  return payload;
}
