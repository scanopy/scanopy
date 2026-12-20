import './manual.ts';
import Prism from 'prismjs';

// Prism core is CommonJS. The production bundle wraps it in a lazy `require_prism()` that runs in
// the body of the module importing it, after that module's other imports. The plugins and
// language components are plain scripts that patch the global `Prism` and run in import order.
// Importing core from its own module means its body, and so `require_prism()`, finishes before
// index.ts evaluates any plugin or language. Import Prism through index.ts, never from here.
export default Prism;
