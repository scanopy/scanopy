import prettier from 'eslint-config-prettier';
import { includeIgnoreFile } from '@eslint/compat';
import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
import { fileURLToPath } from 'node:url';
import ts from 'typescript-eslint';
import { loadConfig } from '@sveltejs/load-config';

const svelteConfig = (await loadConfig('./', { traverse: false }))?.config;

const gitignorePath = fileURLToPath(new URL('./.gitignore', import.meta.url));

export default [
	includeIgnoreFile(gitignorePath),
	js.configs.recommended,
	...ts.configs.recommended,
	...svelte.configs.recommended,
	prettier,
	...svelte.configs.prettier,
	{
		ignores: [
			'tsconfig.json',
			'*.config.js',
			'*.config.ts',
			'build/',
			'.svelte-kit/',
			'src/paraglide/'
		]
	},
	{
		languageOptions: {
			globals: { ...globals.browser, ...globals.node }
		},
		rules: {
			// typescript-eslint strongly recommend that you do not use the no-undef lint rule on TypeScript projects.
			// see: https://typescript-eslint.io/troubleshooting/faqs/eslint/#i-get-errors-from-the-no-undef-rule-about-global-variables-not-being-defined-even-though-there-are-no-typescript-errors
			'no-undef': 'off'
		}
	},
	{
		files: ['**/*.svelte', '**/*.svelte.ts', '**/*.svelte.js'],
		languageOptions: {
			parserOptions: {
				projectService: true,
				extraFileExtensions: ['.svelte'],
				parser: ts.parser,
				svelteConfig
			}
		}
	},
	{
		files: ['**/GenericCard.svelte'],
		rules: {
			'svelte/no-navigation-without-resolve': 'off'
		}
	},
	{
		files: ['**/UseCaseStep.svelte'],
		rules: {
			// i18n message contains safe HTML for commercial notice link
			'svelte/no-at-html-tags': 'off'
		}
	},
	{
		// Prism plugins and languages must evaluate after Prism core, which only
		// src/lib/shared/utils/prism/ arranges in the production bundle.
		files: ['src/**/*.ts', 'src/**/*.svelte'],
		ignores: ['src/lib/shared/utils/prism/**'],
		rules: {
			'no-restricted-imports': [
				'error',
				{
					patterns: [
						{
							group: ['prismjs', 'prismjs/**'],
							message:
								'Import Prism from #lib/shared/utils/prism/index.ts, and add languages, plugins and themes there, so they load after Prism core.'
						}
					]
				}
			]
		}
	}
];
