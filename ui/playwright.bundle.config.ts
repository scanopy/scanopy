import { defineConfig } from '@playwright/test';

// Checks the production build in build/, so run `npm run build` first. Needs no backend and no
// preview server: the spec serves build/ through request interception.
export default defineConfig({
	testDir: './tests/bundle',
	timeout: 300_000,
	reporter: 'list',
	use: { headless: true, browserName: 'chromium' }
});
