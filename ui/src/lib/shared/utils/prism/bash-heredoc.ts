import Prism from './core.ts';
import 'prismjs/components/prism-bash';

// Prism's bash grammar reads a here-document with a quoted tag (`<<'SCRIPT'`) as one string, since
// the shell doesn't expand it. The install commands wrap a whole script that way so it runs in bash
// from any shell, which left the script in a single string color. This token highlights the body
// as bash and keeps the two tags as strings. It sits before `comment` so it matches before the
// grammar's own here-document string does.
Prism.languages.insertBefore('bash', 'comment', {
	'heredoc-script': {
		pattern:
			/((?:^|[^<])<<-?\s*)(["'])(\w+)\2[ \t]*(?:\r?\n|\r)[\s\S]*?(?:\r?\n|\r)\3(?=[ \t]*(?:\r?\n|\r|$))/,
		lookbehind: true,
		greedy: true,
		inside: {
			'heredoc-delimiter': { pattern: /^(["'])\w+\1|\w+$/, alias: 'string' },
			rest: Prism.languages.bash
		}
	}
});
