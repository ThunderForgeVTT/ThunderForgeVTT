# Compression on the built image (FR-006)

Measured 2026-12-31. Every file in the image (782) was asked for with four
`Accept-Encoding` headers, twice each, so both the first answer and the one
from memory were seen. Every answer decoded to the file's exact bytes.

- Chrome and Firefox: `gzip, deflate, br, zstd`
- Safari: `gzip, deflate, br`
- a browser without HTTPS: `gzip, deflate`
- none

Chrome, Firefox and Safari got the same answers.

| What | Files | Plain | Sent to browsers | As | Before this change |
|---|---|---|---|---|---|
| engine and other wasm | 7 | 38,951 KB | 7,327 KB | brotli | the same |
| scripts | 338 | 6,106 KB | 1,429 KB | brotli | the same |
| stylesheets | 8 | 187 KB | 30 KB | brotli | the same |
| JSON (maps, game systems) | 28 | 508 KB | 57 KB | brotli | gzip, 70 KB |
| the two pages | 2 | 3.5 KB | 1.1 KB | brotli | gzip, 1.6 KB |
| SVG | 3 | 2.0 KB | 0.9 KB | brotli | gzip, 1.0 KB |
| the demo's source maps | 323 | 15,292 KB | 3,471 KB | brotli | **uncompressed** |
| pictures and fonts | 71 | | | as they are | already compressed |

Without brotli, all but source maps and text files are gzipped. Only
developer tools ask for source maps.

Gzipped on purpose: `engine.json` (193 bytes, rewritten after the copies are
made), and the answers the server makes itself, `/telemetry.json` (127 bytes)
and `/gh/*` (`/gh/repo`: 7.1 KB, sent as 1.4 KB).

The copies add about 3.5 MB. The image is 193 MB, nginx's was 237 MB
(SC-008). zstd was measured and not added: research R5.
