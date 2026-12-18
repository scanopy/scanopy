// Prism core reads `Prism.manual` when it initializes and, unless it is set, highlights every
// `code[class*="language-"]` on the page at DOMContentLoaded. The Prism component highlights its
// own element, so turn that off. This must evaluate before Prism core, which core.ts arranges.
(globalThis as { Prism?: unknown }).Prism = { manual: true };
