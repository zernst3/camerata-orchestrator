# Third-party notices

Camerata does not ship the programs and packages below. It downloads each one on first use, from the source named in its row, into its own tooling folder (see `docs/USER_GUIDE.md`, "Camerata installs every scan tool itself"), and runs it there as a separate program. Each download keeps the license files its release carries. `lzma-rs`, the gitoxide crates and the crates of the Bombe background in the last two sections are the exception: they are Rust libraries compiled into Camerata.

The license of each package is the one its own release metadata declares (`package-lock.json` for npm packages; the package index's metadata for Python packages, as written there, or the project's LICENSE file where the metadata names none). The table is checked against the pins, the lockfile and the requirements by `crates/server/src/pinned_tools/notices_tests.rs`, so a version bump that forgets this file fails the build.

## Tools and runtimes

| Name | Version | License | Source |
|---|---|---|---|
| ruff | 0.17.5 | MIT | https://github.com/astral-sh/ruff/releases/download/0.17.5/ |
| node | v24.22.3 | MIT (Node.js; its bundled npm is Artistic-2.0, and the third-party licenses are in the release's LICENSE file) | https://nodejs.org/dist/v24.22.3/ |
| python | 3.12.16+20261110 | PSF-2.0 (CPython), with the licenses of its bundled components; the python-build-standalone build scripts are MPL-2.0 | https://github.com/astral-sh/python-build-standalone/releases/download/20261110/ |
| osv-scanner | v1.9.2 | Apache-2.0 | https://github.com/google/osv-scanner/releases/download/v1.9.2/ |
| typst | 0.15.0 | Apache-2.0 (its `LICENSE` and `NOTICE` are installed beside the binary) | https://github.com/typst/typst/releases/download/v0.15.0/ |
| lzma-rs | 0.3.0 | MIT (compiled into Camerata; unpacks the Typst archive) | https://crates.io/crates/lzma-rs/0.3.0 |

## semgrep and the Python packages it needs

Installed by pip from the Python package index with `--require-hashes`, from `crates/server/assets/semgrep/requirements.txt`. semgrep runs unmodified, as a separate program. `pywin32` is listed in the requirements for Windows only and is never installed on the platforms Camerata supports.

| Name | Version | License | Source |
|---|---|---|---|
| annotated-types | 0.8.0 | MIT | https://pypi.org/project/annotated-types/0.8.0/ |
| anyio | 4.16.0 | MIT | https://pypi.org/project/anyio/4.16.0/ |
| attrs | 26.1.0 | MIT | https://pypi.org/project/attrs/26.1.0/ |
| boltons | 21.0.0 | BSD | https://pypi.org/project/boltons/21.0.0/ |
| bracex | 3.2.2 | MIT | https://pypi.org/project/bracex/3.2.2/ |
| certifi | 2026.10.23 | MPL-2.0 | https://pypi.org/project/certifi/2026.10.23/ |
| cffi | 2.1.1 | MIT-0 | https://pypi.org/project/cffi/2.1.1/ |
| charset-normalizer | 3.5.2 | MIT | https://pypi.org/project/charset-normalizer/3.5.2/ |
| click | 8.4.2 | BSD-3-Clause | https://pypi.org/project/click/8.4.2/ |
| click-option-group | 0.5.9 | BSD-3-Clause | https://pypi.org/project/click-option-group/0.5.9/ |
| colorama | 0.4.6 | BSD | https://pypi.org/project/colorama/0.4.6/ |
| cryptography | 50.0.2 | Apache-2.0 OR BSD-3-Clause | https://pypi.org/project/cryptography/50.0.2/ |
| exceptiongroup | 1.2.2 | MIT | https://pypi.org/project/exceptiongroup/1.2.2/ |
| face | 26.0.1 | BSD-3-Clause (from the project's LICENSE file; the package metadata names none) | https://pypi.org/project/face/26.0.1/ |
| glom | 25.12.0 | BSD | https://pypi.org/project/glom/25.12.0/ |
| googleapis-common-protos | 1.76.0 | Apache-2.0 | https://pypi.org/project/googleapis-common-protos/1.76.0/ |
| h11 | 0.16.0 | MIT | https://pypi.org/project/h11/0.16.0/ |
| httpcore | 1.0.9 | BSD-3-Clause | https://pypi.org/project/httpcore/1.0.9/ |
| httpx | 0.28.1 | BSD-3-Clause | https://pypi.org/project/httpx/0.28.1/ |
| httpx-sse | 0.4.3 | MIT | https://pypi.org/project/httpx-sse/0.4.3/ |
| idna | 3.20 | BSD-3-Clause | https://pypi.org/project/idna/3.20/ |
| importlib-metadata | 8.7.1 | Apache-2.0 | https://pypi.org/project/importlib-metadata/8.7.1/ |
| jsonschema | 4.25.1 | MIT | https://pypi.org/project/jsonschema/4.25.1/ |
| jsonschema-specifications | 2025.9.1 | MIT | https://pypi.org/project/jsonschema-specifications/2025.9.1/ |
| markdown-it-py | 4.3.0 | MIT | https://pypi.org/project/markdown-it-py/4.3.0/ |
| mcp | 1.29.0 | MIT | https://pypi.org/project/mcp/1.29.0/ |
| mdurl | 0.1.2 | MIT | https://pypi.org/project/mdurl/0.1.2/ |
| opentelemetry-api | 1.37.0 | Apache-2.0 | https://pypi.org/project/opentelemetry-api/1.37.0/ |
| opentelemetry-exporter-otlp-proto-common | 1.37.0 | Apache-2.0 | https://pypi.org/project/opentelemetry-exporter-otlp-proto-common/1.37.0/ |
| opentelemetry-exporter-otlp-proto-http | 1.37.0 | Apache-2.0 | https://pypi.org/project/opentelemetry-exporter-otlp-proto-http/1.37.0/ |
| opentelemetry-instrumentation | 0.58b0 | Apache-2.0 | https://pypi.org/project/opentelemetry-instrumentation/0.58b0/ |
| opentelemetry-instrumentation-requests | 0.58b0 | Apache-2.0 | https://pypi.org/project/opentelemetry-instrumentation-requests/0.58b0/ |
| opentelemetry-instrumentation-threading | 0.58b0 | Apache-2.0 | https://pypi.org/project/opentelemetry-instrumentation-threading/0.58b0/ |
| opentelemetry-proto | 1.37.0 | Apache-2.0 | https://pypi.org/project/opentelemetry-proto/1.37.0/ |
| opentelemetry-sdk | 1.37.0 | Apache-2.0 | https://pypi.org/project/opentelemetry-sdk/1.37.0/ |
| opentelemetry-semantic-conventions | 0.58b0 | Apache-2.0 | https://pypi.org/project/opentelemetry-semantic-conventions/0.58b0/ |
| opentelemetry-util-http | 0.58b0 | Apache-2.0 | https://pypi.org/project/opentelemetry-util-http/0.58b0/ |
| packaging | 26.3 | Apache-2.0 OR BSD-2-Clause | https://pypi.org/project/packaging/26.3/ |
| peewee | 3.19.0 | MIT (from the project's LICENSE file; the package metadata names none) | https://pypi.org/project/peewee/3.19.0/ |
| protobuf | 6.33.6 | BSD-3-Clause | https://pypi.org/project/protobuf/6.33.6/ |
| pycparser | 3.12 | BSD-3-Clause | https://pypi.org/project/pycparser/3.12/ |
| pydantic | 2.14.3 | MIT | https://pypi.org/project/pydantic/2.14.3/ |
| pydantic-core | 2.50.4 | MIT | https://pypi.org/project/pydantic-core/2.50.4/ |
| pydantic-settings | 2.16.2 | MIT | https://pypi.org/project/pydantic-settings/2.16.2/ |
| pygments | 2.21.0 | BSD-2-Clause | https://pypi.org/project/pygments/2.21.0/ |
| pyjwt | 2.15.1 | MIT | https://pypi.org/project/pyjwt/2.15.1/ |
| python-dotenv | 1.2.4 | BSD-3-Clause | https://pypi.org/project/python-dotenv/1.2.4/ |
| python-multipart | 0.0.33 | Apache-2.0 | https://pypi.org/project/python-multipart/0.0.33/ |
| pywin32 | 311 | PSF | https://pypi.org/project/pywin32/311/ |
| referencing | 0.37.0 | MIT | https://pypi.org/project/referencing/0.37.0/ |
| requests | 2.34.2 | Apache-2.0 | https://pypi.org/project/requests/2.34.2/ |
| rich | 15.0.0 | MIT | https://pypi.org/project/rich/15.0.0/ |
| rpds-py | 2026.9.1 | MIT | https://pypi.org/project/rpds-py/2026.9.1/ |
| ruamel-yaml | 0.19.1 | MIT | https://pypi.org/project/ruamel-yaml/0.19.1/ |
| ruamel-yaml-clib | 0.2.15 | MIT | https://pypi.org/project/ruamel-yaml-clib/0.2.15/ |
| semantic-version | 2.10.0 | BSD | https://pypi.org/project/semantic-version/2.10.0/ |
| semgrep | 1.185.0 | LGPL-2.1-or-later | https://pypi.org/project/semgrep/1.185.0/ |
| sse-starlette | 3.7.0 | BSD-3-Clause | https://pypi.org/project/sse-starlette/3.7.0/ |
| starlette | 1.10.0 | BSD-3-Clause | https://pypi.org/project/starlette/1.10.0/ |
| structlog | 26.1.0 | MIT OR Apache-2.0 | https://pypi.org/project/structlog/26.1.0/ |
| tomli | 2.4.1 | MIT | https://pypi.org/project/tomli/2.4.1/ |
| typing-extensions | 4.16.0 | PSF-2.0 | https://pypi.org/project/typing-extensions/4.16.0/ |
| typing-inspection | 0.4.5 | MIT | https://pypi.org/project/typing-inspection/0.4.5/ |
| urllib3 | 2.8.0 | MIT | https://pypi.org/project/urllib3/2.8.0/ |
| uvicorn | 0.54.0 | BSD-3-Clause | https://pypi.org/project/uvicorn/0.54.0/ |
| wcmatch | 8.5.2 | MIT | https://pypi.org/project/wcmatch/8.5.2/ |
| wrapt | 1.17.3 | BSD | https://pypi.org/project/wrapt/1.17.3/ |
| zipp | 4.1.2 | MIT | https://pypi.org/project/zipp/4.1.2/ |

## eslint and the npm packages it needs

Installed by npm (`npm ci --ignore-scripts`) from the npm registry, from the lockfile built into Camerata (`crates/server/assets/eslint/package-lock.json`); npm checks every package's integrity hash.

| Name | Version | License | Source |
|---|---|---|---|
| @babel/code-frame | 7.29.20 | MIT | https://registry.npmjs.org/@babel/code-frame/-/code-frame-7.29.20.tgz |
| @babel/compat-data | 7.29.17 | MIT | https://registry.npmjs.org/@babel/compat-data/-/compat-data-7.29.17.tgz |
| @babel/core | 7.29.21 | MIT | https://registry.npmjs.org/@babel/core/-/core-7.29.21.tgz |
| @babel/generator | 7.29.21 | MIT | https://registry.npmjs.org/@babel/generator/-/generator-7.29.21.tgz |
| @babel/helper-compilation-targets | 7.29.17 | MIT | https://registry.npmjs.org/@babel/helper-compilation-targets/-/helper-compilation-targets-7.29.17.tgz |
| @babel/helper-globals | 7.29.17 | MIT | https://registry.npmjs.org/@babel/helper-globals/-/helper-globals-7.29.17.tgz |
| @babel/helper-module-imports | 7.29.17 | MIT | https://registry.npmjs.org/@babel/helper-module-imports/-/helper-module-imports-7.29.17.tgz |
| @babel/helper-module-transforms | 7.29.20 | MIT | https://registry.npmjs.org/@babel/helper-module-transforms/-/helper-module-transforms-7.29.20.tgz |
| @babel/helper-string-parser | 7.29.20 | MIT | https://registry.npmjs.org/@babel/helper-string-parser/-/helper-string-parser-7.29.20.tgz |
| @babel/helper-validator-identifier | 7.29.20 | MIT | https://registry.npmjs.org/@babel/helper-validator-identifier/-/helper-validator-identifier-7.29.20.tgz |
| @babel/helper-validator-option | 7.29.17 | MIT | https://registry.npmjs.org/@babel/helper-validator-option/-/helper-validator-option-7.29.17.tgz |
| @babel/helpers | 7.29.20 | MIT | https://registry.npmjs.org/@babel/helpers/-/helpers-7.29.20.tgz |
| @babel/parser | 7.29.21 | MIT | https://registry.npmjs.org/@babel/parser/-/parser-7.29.21.tgz |
| @babel/template | 7.29.17 | MIT | https://registry.npmjs.org/@babel/template/-/template-7.29.17.tgz |
| @babel/traverse | 7.29.20 | MIT | https://registry.npmjs.org/@babel/traverse/-/traverse-7.29.20.tgz |
| @babel/types | 7.29.20 | MIT | https://registry.npmjs.org/@babel/types/-/types-7.29.20.tgz |
| @eslint-community/eslint-utils | 4.10.1 | MIT | https://registry.npmjs.org/@eslint-community/eslint-utils/-/eslint-utils-4.10.1.tgz |
| @eslint-community/regexpp | 4.12.2 | MIT | https://registry.npmjs.org/@eslint-community/regexpp/-/regexpp-4.12.2.tgz |
| @eslint/config-array | 0.21.2 | Apache-2.0 | https://registry.npmjs.org/@eslint/config-array/-/config-array-0.21.2.tgz |
| @eslint/config-helpers | 0.4.2 | Apache-2.0 | https://registry.npmjs.org/@eslint/config-helpers/-/config-helpers-0.4.2.tgz |
| @eslint/core | 0.17.0 | Apache-2.0 | https://registry.npmjs.org/@eslint/core/-/core-0.17.0.tgz |
| @eslint/eslintrc | 3.3.7 | MIT | https://registry.npmjs.org/@eslint/eslintrc/-/eslintrc-3.3.7.tgz |
| @eslint/js | 9.39.5 | MIT | https://registry.npmjs.org/@eslint/js/-/js-9.39.5.tgz |
| @eslint/object-schema | 2.1.7 | Apache-2.0 | https://registry.npmjs.org/@eslint/object-schema/-/object-schema-2.1.7.tgz |
| @eslint/plugin-kit | 0.4.1 | Apache-2.0 | https://registry.npmjs.org/@eslint/plugin-kit/-/plugin-kit-0.4.1.tgz |
| @humanfs/core | 0.19.2 | Apache-2.0 | https://registry.npmjs.org/@humanfs/core/-/core-0.19.2.tgz |
| @humanfs/node | 0.16.8 | Apache-2.0 | https://registry.npmjs.org/@humanfs/node/-/node-0.16.8.tgz |
| @humanfs/types | 0.15.0 | Apache-2.0 | https://registry.npmjs.org/@humanfs/types/-/types-0.15.0.tgz |
| @humanwhocodes/module-importer | 1.0.1 | Apache-2.0 | https://registry.npmjs.org/@humanwhocodes/module-importer/-/module-importer-1.0.1.tgz |
| @humanwhocodes/retry | 0.4.3 | Apache-2.0 | https://registry.npmjs.org/@humanwhocodes/retry/-/retry-0.4.3.tgz |
| @jridgewell/gen-mapping | 0.3.13 | MIT | https://registry.npmjs.org/@jridgewell/gen-mapping/-/gen-mapping-0.3.13.tgz |
| @jridgewell/remapping | 2.3.5 | MIT | https://registry.npmjs.org/@jridgewell/remapping/-/remapping-2.3.5.tgz |
| @jridgewell/resolve-uri | 3.1.3 | MIT | https://registry.npmjs.org/@jridgewell/resolve-uri/-/resolve-uri-3.1.3.tgz |
| @jridgewell/sourcemap-codec | 1.6.0 | MIT | https://registry.npmjs.org/@jridgewell/sourcemap-codec/-/sourcemap-codec-1.6.0.tgz |
| @jridgewell/trace-mapping | 0.3.31 | MIT | https://registry.npmjs.org/@jridgewell/trace-mapping/-/trace-mapping-0.3.31.tgz |
| @types/estree | 1.0.9 | MIT | https://registry.npmjs.org/@types/estree/-/estree-1.0.9.tgz |
| @types/json-schema | 7.0.15 | MIT | https://registry.npmjs.org/@types/json-schema/-/json-schema-7.0.15.tgz |
| @typescript-eslint/eslint-plugin | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/eslint-plugin/-/eslint-plugin-8.72.0.tgz |
| @typescript-eslint/parser | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/parser/-/parser-8.72.0.tgz |
| @typescript-eslint/project-service | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/project-service/-/project-service-8.72.0.tgz |
| @typescript-eslint/scope-manager | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/scope-manager/-/scope-manager-8.72.0.tgz |
| @typescript-eslint/tsconfig-utils | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/tsconfig-utils/-/tsconfig-utils-8.72.0.tgz |
| @typescript-eslint/type-utils | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/type-utils/-/type-utils-8.72.0.tgz |
| @typescript-eslint/types | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/types/-/types-8.72.0.tgz |
| @typescript-eslint/typescript-estree | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/typescript-estree/-/typescript-estree-8.72.0.tgz |
| @typescript-eslint/utils | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/utils/-/utils-8.72.0.tgz |
| @typescript-eslint/visitor-keys | 8.72.0 | MIT | https://registry.npmjs.org/@typescript-eslint/visitor-keys/-/visitor-keys-8.72.0.tgz |
| acorn | 8.19.0 | MIT | https://registry.npmjs.org/acorn/-/acorn-8.19.0.tgz |
| acorn-jsx | 5.3.2 | MIT | https://registry.npmjs.org/acorn-jsx/-/acorn-jsx-5.3.2.tgz |
| ajv | 6.15.0 | MIT | https://registry.npmjs.org/ajv/-/ajv-6.15.0.tgz |
| ansi-styles | 4.3.0 | MIT | https://registry.npmjs.org/ansi-styles/-/ansi-styles-4.3.0.tgz |
| argparse | 2.0.1 | Python-2.0 | https://registry.npmjs.org/argparse/-/argparse-2.0.1.tgz |
| balanced-match | 1.0.2 | MIT | https://registry.npmjs.org/balanced-match/-/balanced-match-1.0.2.tgz |
| balanced-match | 4.0.4 | MIT | https://registry.npmjs.org/balanced-match/-/balanced-match-4.0.4.tgz |
| baseline-browser-mapping | 2.11.46 | Apache-2.0 | https://registry.npmjs.org/baseline-browser-mapping/-/baseline-browser-mapping-2.11.46.tgz |
| brace-expansion | 1.1.21 | MIT | https://registry.npmjs.org/brace-expansion/-/brace-expansion-1.1.21.tgz |
| brace-expansion | 5.0.12 | MIT | https://registry.npmjs.org/brace-expansion/-/brace-expansion-5.0.12.tgz |
| browserslist | 4.30.0 | MIT | https://registry.npmjs.org/browserslist/-/browserslist-4.30.0.tgz |
| callsites | 3.1.0 | MIT | https://registry.npmjs.org/callsites/-/callsites-3.1.0.tgz |
| caniuse-lite | 1.0.30001835 | CC-BY-4.0 | https://registry.npmjs.org/caniuse-lite/-/caniuse-lite-1.0.30001835.tgz |
| chalk | 4.1.2 | MIT | https://registry.npmjs.org/chalk/-/chalk-4.1.2.tgz |
| color-convert | 2.0.1 | MIT | https://registry.npmjs.org/color-convert/-/color-convert-2.0.1.tgz |
| color-name | 1.1.4 | MIT | https://registry.npmjs.org/color-name/-/color-name-1.1.4.tgz |
| concat-map | 0.0.1 | MIT | https://registry.npmjs.org/concat-map/-/concat-map-0.0.1.tgz |
| convert-source-map | 2.0.0 | MIT | https://registry.npmjs.org/convert-source-map/-/convert-source-map-2.0.0.tgz |
| cross-spawn | 7.0.6 | MIT | https://registry.npmjs.org/cross-spawn/-/cross-spawn-7.0.6.tgz |
| debug | 4.4.3 | MIT | https://registry.npmjs.org/debug/-/debug-4.4.3.tgz |
| deep-is | 0.1.4 | MIT | https://registry.npmjs.org/deep-is/-/deep-is-0.1.4.tgz |
| electron-to-chromium | 1.5.514 | ISC | https://registry.npmjs.org/electron-to-chromium/-/electron-to-chromium-1.5.514.tgz |
| escalade | 3.2.0 | MIT | https://registry.npmjs.org/escalade/-/escalade-3.2.0.tgz |
| escape-string-regexp | 4.0.0 | MIT | https://registry.npmjs.org/escape-string-regexp/-/escape-string-regexp-4.0.0.tgz |
| eslint | 9.39.5 | MIT | https://registry.npmjs.org/eslint/-/eslint-9.39.5.tgz |
| eslint-plugin-jest | 28.14.0 | MIT | https://registry.npmjs.org/eslint-plugin-jest/-/eslint-plugin-jest-28.14.0.tgz |
| eslint-plugin-react-hooks | 7.1.1 | MIT | https://registry.npmjs.org/eslint-plugin-react-hooks/-/eslint-plugin-react-hooks-7.1.1.tgz |
| eslint-scope | 8.4.0 | BSD-2-Clause | https://registry.npmjs.org/eslint-scope/-/eslint-scope-8.4.0.tgz |
| eslint-visitor-keys | 3.4.3 | Apache-2.0 | https://registry.npmjs.org/eslint-visitor-keys/-/eslint-visitor-keys-3.4.3.tgz |
| eslint-visitor-keys | 4.2.1 | Apache-2.0 | https://registry.npmjs.org/eslint-visitor-keys/-/eslint-visitor-keys-4.2.1.tgz |
| eslint-visitor-keys | 5.0.1 | Apache-2.0 | https://registry.npmjs.org/eslint-visitor-keys/-/eslint-visitor-keys-5.0.1.tgz |
| espree | 10.4.0 | BSD-2-Clause | https://registry.npmjs.org/espree/-/espree-10.4.0.tgz |
| esquery | 1.7.0 | BSD-3-Clause | https://registry.npmjs.org/esquery/-/esquery-1.7.0.tgz |
| esrecurse | 4.3.0 | BSD-2-Clause | https://registry.npmjs.org/esrecurse/-/esrecurse-4.3.0.tgz |
| estraverse | 5.3.0 | BSD-2-Clause | https://registry.npmjs.org/estraverse/-/estraverse-5.3.0.tgz |
| esutils | 2.0.3 | BSD-2-Clause | https://registry.npmjs.org/esutils/-/esutils-2.0.3.tgz |
| fast-deep-equal | 3.1.3 | MIT | https://registry.npmjs.org/fast-deep-equal/-/fast-deep-equal-3.1.3.tgz |
| fast-json-stable-stringify | 2.1.0 | MIT | https://registry.npmjs.org/fast-json-stable-stringify/-/fast-json-stable-stringify-2.1.0.tgz |
| fast-levenshtein | 2.0.6 | MIT | https://registry.npmjs.org/fast-levenshtein/-/fast-levenshtein-2.0.6.tgz |
| fdir | 6.5.0 | MIT | https://registry.npmjs.org/fdir/-/fdir-6.5.0.tgz |
| file-entry-cache | 8.0.0 | MIT | https://registry.npmjs.org/file-entry-cache/-/file-entry-cache-8.0.0.tgz |
| find-up | 5.0.0 | MIT | https://registry.npmjs.org/find-up/-/find-up-5.0.0.tgz |
| flat-cache | 4.0.1 | MIT | https://registry.npmjs.org/flat-cache/-/flat-cache-4.0.1.tgz |
| flatted | 3.4.4 | ISC | https://registry.npmjs.org/flatted/-/flatted-3.4.4.tgz |
| gensync | 1.0.0-beta.2 | MIT | https://registry.npmjs.org/gensync/-/gensync-1.0.0-beta.2.tgz |
| glob-parent | 6.0.2 | ISC | https://registry.npmjs.org/glob-parent/-/glob-parent-6.0.2.tgz |
| globals | 14.0.0 | MIT | https://registry.npmjs.org/globals/-/globals-14.0.0.tgz |
| has-flag | 4.0.0 | MIT | https://registry.npmjs.org/has-flag/-/has-flag-4.0.0.tgz |
| hermes-estree | 0.25.1 | MIT | https://registry.npmjs.org/hermes-estree/-/hermes-estree-0.25.1.tgz |
| hermes-parser | 0.25.1 | MIT | https://registry.npmjs.org/hermes-parser/-/hermes-parser-0.25.1.tgz |
| ignore | 5.3.2 | MIT | https://registry.npmjs.org/ignore/-/ignore-5.3.2.tgz |
| ignore | 7.0.13 | MIT | https://registry.npmjs.org/ignore/-/ignore-7.0.13.tgz |
| import-fresh | 3.3.1 | MIT | https://registry.npmjs.org/import-fresh/-/import-fresh-3.3.1.tgz |
| imurmurhash | 0.1.4 | MIT | https://registry.npmjs.org/imurmurhash/-/imurmurhash-0.1.4.tgz |
| is-extglob | 2.1.1 | MIT | https://registry.npmjs.org/is-extglob/-/is-extglob-2.1.1.tgz |
| is-glob | 4.0.3 | MIT | https://registry.npmjs.org/is-glob/-/is-glob-4.0.3.tgz |
| isexe | 2.0.0 | ISC | https://registry.npmjs.org/isexe/-/isexe-2.0.0.tgz |
| js-tokens | 4.0.0 | MIT | https://registry.npmjs.org/js-tokens/-/js-tokens-4.0.0.tgz |
| js-yaml | 4.3.2 | MIT | https://registry.npmjs.org/js-yaml/-/js-yaml-4.3.2.tgz |
| jsesc | 3.1.0 | MIT | https://registry.npmjs.org/jsesc/-/jsesc-3.1.0.tgz |
| json-buffer | 3.0.1 | MIT | https://registry.npmjs.org/json-buffer/-/json-buffer-3.0.1.tgz |
| json-schema-traverse | 0.4.1 | MIT | https://registry.npmjs.org/json-schema-traverse/-/json-schema-traverse-0.4.1.tgz |
| json-stable-stringify-without-jsonify | 1.0.1 | MIT | https://registry.npmjs.org/json-stable-stringify-without-jsonify/-/json-stable-stringify-without-jsonify-1.0.1.tgz |
| json5 | 2.2.3 | MIT | https://registry.npmjs.org/json5/-/json5-2.2.3.tgz |
| keyv | 4.5.4 | MIT | https://registry.npmjs.org/keyv/-/keyv-4.5.4.tgz |
| levn | 0.4.1 | MIT | https://registry.npmjs.org/levn/-/levn-0.4.1.tgz |
| locate-path | 6.0.0 | MIT | https://registry.npmjs.org/locate-path/-/locate-path-6.0.0.tgz |
| lodash.merge | 4.6.2 | MIT | https://registry.npmjs.org/lodash.merge/-/lodash.merge-4.6.2.tgz |
| lru-cache | 5.1.1 | ISC | https://registry.npmjs.org/lru-cache/-/lru-cache-5.1.1.tgz |
| minimatch | 3.1.5 | ISC | https://registry.npmjs.org/minimatch/-/minimatch-3.1.5.tgz |
| minimatch | 10.2.6 | BlueOak-1.0.0 | https://registry.npmjs.org/minimatch/-/minimatch-10.2.6.tgz |
| ms | 2.1.3 | MIT | https://registry.npmjs.org/ms/-/ms-2.1.3.tgz |
| natural-compare | 1.4.0 | MIT | https://registry.npmjs.org/natural-compare/-/natural-compare-1.4.0.tgz |
| node-releases | 2.0.70 | MIT | https://registry.npmjs.org/node-releases/-/node-releases-2.0.70.tgz |
| optionator | 0.9.4 | MIT | https://registry.npmjs.org/optionator/-/optionator-0.9.4.tgz |
| p-limit | 3.1.0 | MIT | https://registry.npmjs.org/p-limit/-/p-limit-3.1.0.tgz |
| p-locate | 5.0.0 | MIT | https://registry.npmjs.org/p-locate/-/p-locate-5.0.0.tgz |
| parent-module | 1.0.1 | MIT | https://registry.npmjs.org/parent-module/-/parent-module-1.0.1.tgz |
| path-exists | 4.0.0 | MIT | https://registry.npmjs.org/path-exists/-/path-exists-4.0.0.tgz |
| path-key | 3.1.1 | MIT | https://registry.npmjs.org/path-key/-/path-key-3.1.1.tgz |
| picocolors | 1.1.1 | ISC | https://registry.npmjs.org/picocolors/-/picocolors-1.1.1.tgz |
| picomatch | 4.0.7 | MIT | https://registry.npmjs.org/picomatch/-/picomatch-4.0.7.tgz |
| prelude-ls | 1.2.1 | MIT | https://registry.npmjs.org/prelude-ls/-/prelude-ls-1.2.1.tgz |
| punycode | 2.3.1 | MIT | https://registry.npmjs.org/punycode/-/punycode-2.3.1.tgz |
| resolve-from | 4.0.0 | MIT | https://registry.npmjs.org/resolve-from/-/resolve-from-4.0.0.tgz |
| semver | 6.3.2 | ISC | https://registry.npmjs.org/semver/-/semver-6.3.2.tgz |
| semver | 7.8.5 | ISC | https://registry.npmjs.org/semver/-/semver-7.8.5.tgz |
| shebang-command | 2.0.0 | MIT | https://registry.npmjs.org/shebang-command/-/shebang-command-2.0.0.tgz |
| shebang-regex | 3.0.0 | MIT | https://registry.npmjs.org/shebang-regex/-/shebang-regex-3.0.0.tgz |
| strip-json-comments | 3.1.1 | MIT | https://registry.npmjs.org/strip-json-comments/-/strip-json-comments-3.1.1.tgz |
| supports-color | 7.2.0 | MIT | https://registry.npmjs.org/supports-color/-/supports-color-7.2.0.tgz |
| tinyglobby | 0.2.17 | MIT | https://registry.npmjs.org/tinyglobby/-/tinyglobby-0.2.17.tgz |
| ts-api-utils | 2.5.0 | MIT | https://registry.npmjs.org/ts-api-utils/-/ts-api-utils-2.5.0.tgz |
| type-check | 0.4.0 | MIT | https://registry.npmjs.org/type-check/-/type-check-0.4.0.tgz |
| typescript | 6.0.3 | Apache-2.0 | https://registry.npmjs.org/typescript/-/typescript-6.0.3.tgz |
| update-browserslist-db | 1.4.0 | MIT | https://registry.npmjs.org/update-browserslist-db/-/update-browserslist-db-1.4.0.tgz |
| uri-js | 4.4.1 | BSD-2-Clause | https://registry.npmjs.org/uri-js/-/uri-js-4.4.1.tgz |
| which | 2.0.2 | ISC | https://registry.npmjs.org/which/-/which-2.0.2.tgz |
| word-wrap | 1.2.5 | MIT | https://registry.npmjs.org/word-wrap/-/word-wrap-1.2.5.tgz |
| yallist | 3.1.1 | ISC | https://registry.npmjs.org/yallist/-/yallist-3.1.1.tgz |
| yocto-queue | 0.1.0 | MIT | https://registry.npmjs.org/yocto-queue/-/yocto-queue-0.1.0.tgz |
| zod | 4.6.7 | MIT | https://registry.npmjs.org/zod/-/zod-4.6.7.tgz |
| zod-validation-error | 4.0.2 | MIT | https://registry.npmjs.org/zod-validation-error/-/zod-validation-error-4.0.2.tgz |

## In-process git: gitoxide and the crates it needs

Camerata reads, clones and fetches git repositories in-process through **gitoxide**
(<https://github.com/GitoxideLabs/gitoxide>), copyright Sebastian Thiel and the gitoxide
contributors, used unmodified under the **MIT license or the Apache License 2.0**, at the user's
choice. The full texts are in each crate's published source (`LICENSE-MIT` and `LICENSE-APACHE`).
Camerata uses gitoxide so that the user's machine needs no git; see
[`TECHNICAL.md`](TECHNICAL.md#git-handling-without-a-system-git-587).

Every crate gitoxide added to `Cargo.lock`, by license. Each one passes the license allow list in
`deny.toml` (an `OR` license passes when one of its options is on the list).

| License | Crates |
|---|---|
| MIT OR Apache-2.0 | `gix` 0.91.0 and its 55 MIT OR Apache-2.0 `gix-*` crates (actor, attributes, bitmap, chunk, command, commitgraph, config, config-value, credentials, date, diff, dir, discover, encoding, error, filter, fs, glob, hash, hashtable, ignore, index, lock, macros, negotiate, note, object, odb, pack, packetline, parallel, path, pathspec, prompt, protocol, quote, ref, refspec, revision, revwalk, sec, shallow, status, submodule, tempfile, trace, transport, traverse, url, utils, validate, worktree, worktree-state, worktree-stream, zlib), `reqwest` 0.13.5, `rustls-platform-verifier` 0.7.1, `rustls-platform-verifier-android` 0.2.0, `sha1dc` 0.1.5, `arc-swap`, `crossbeam`, `defmt` (embedded targets only, never compiled here), `hashbrown` 0.14 and 0.16, `io-close`, `lock_api` 0.5, `parking_lot` 0.13, `parking_lot_core` 0.10, `syn` 3 (a proc macro of `gix-macros`), `system-configuration`, `windows-registry` |
| MIT | `clru`, `dashmap`, `dua-core`, `faster-hex`, `nonempty`, `prodash`, `redox_syscall` 0.9 |
| Apache-2.0 | `gix-imara-diff`, `unicode-bom` |
| Apache-2.0 OR MIT | `portable-atomic`, `portable-atomic-util` |
| Apache-2.0 OR ISC OR MIT | `rustls-native-certs` |
| Unlicense OR MIT | `jiff`, `jiff-core`, `jiff-static`, `jiff-tzdb`, `jiff-tzdb-platform` |
| Zlib | `foldhash` 0.2 |
| CDLA-Permissive-2.0 | `webpki-root-certs` |

Two crates already in the lock moved up to the minimum gitoxide requires: `libc` 0.2.186 to
0.2.191 and `memmap2` 0.9.10 to 0.9.11.

## The Bombe background: three-d and the crates it needs

The 3D scene behind the app (`crates/ui/bombe-scene`) is drawn by **three-d**
(<https://github.com/asny/three-d>), copyright Asger Nyman Christiansen and its contributors. The
crates below are compiled into `crates/ui/assets/bombe/scene.wasm`; their versions are those of
`crates/ui/bombe-scene/Cargo.lock`, which is separate from the app's own.

| License | Crates |
|---|---|
| MIT | `three-d` 0.19.0, `three-d-asset` 0.10.0, `libm` 0.2.16, `slab` 0.4.12 |
| MIT OR Apache-2.0 | `cfg-if` 1.0.5, `futures-core` 0.3.34, `futures-task` 0.3.34, `futures-util` 0.3.34, `half` 2.7.1, `js-sys` 0.3.99, `num-traits` 0.2.19, `once_cell` 1.21.4, `pin-project-lite` 0.2.19, `thiserror` 2.0.21, `wasm-bindgen` 0.2.122, `wasm-bindgen-shared` 0.2.122, `web-sys` 0.3.99 |
| Apache-2.0 | `approx` 0.4.0, `cgmath` 0.18.0, `open-enum` 0.5.3 |
| MIT OR Apache-2.0 OR Zlib | `glow` 0.17.0 |
| BSD-2-Clause OR Apache-2.0 OR MIT | `zerocopy` 0.8.66 |
| BSD-3-Clause | `instant` 0.1.13 |
| Zlib | `slotmap` 1.1.1 |
| (MIT OR Apache-2.0) AND Unicode-3.0 | `unicode-ident` 1.0.27 |
