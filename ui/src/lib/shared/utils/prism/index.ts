// The one entry point for Prism. Core comes first (see core.ts); every plugin and language goes
// after it, here. ESLint refuses `prismjs` imports anywhere else.
import Prism from './core.ts';
import 'prismjs/plugins/line-numbers/prism-line-numbers';
import 'prismjs/plugins/line-numbers/prism-line-numbers.css';
import 'prismjs/themes/prism-twilight.css';
import 'prismjs/components/prism-yaml';
import 'prismjs/components/prism-json';
import 'prismjs/components/prism-bash';
import 'prismjs/components/prism-powershell';
import './bash-heredoc.ts';

export default Prism;
