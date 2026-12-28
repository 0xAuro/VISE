// SPDX-License-Identifier: MIT
export const native = !!window.__TAURI_INTERNALS__;
export const preview = !native;
export async function invoke(command, args = {}) {
  if (native) return window.__TAURI_INTERNALS__.invoke(command, args);
  if (window.__VISE_MOCK__) {
    return typeof window.__VISE_MOCK__ === "function"
      ? window.__VISE_MOCK__(command, args)
      : window.__VISE_MOCK__.invoke(command, args);
  }
  const { demoInvoke } = await import("./preview.js");
  return demoInvoke(command, args);
}
export const normalizeInspection = (report) => report;
export async function listenForModelDrop(onPath) {
  if (!native) return () => {};
  const api = window.__TAURI_INTERNALS__;
  const event = "tauri://drag-drop";
  const handler = api.transformCallback((message) => {
    const path = message.payload?.paths?.find((path) =>
      /\.(glb|obj|zdr|zdd|zft)$/i.test(path),
    );
    if (path) onPath(path);
  });
  try {
    const eventId = await api.invoke("plugin:event|listen", {
      event,
      target: { kind: "Any" },
      handler,
    });
    return () => {
      api.unregisterCallback?.(handler);
      api.invoke("plugin:event|unlisten", { event, eventId }).catch(() => {});
    };
  } catch (error) {
    api.unregisterCallback?.(handler);
    throw error;
  }
}
