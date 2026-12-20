/**
 * First-party cookies the app shares with scanopy.net: the consent choice and the first touch.
 * On a `*.scanopy.net` host they are scoped to `.scanopy.net`, so the website and the app read
 * the same cookie; anywhere else (local dev, a self-hosted server) they stay on the host.
 */

function cookieDomain(): string {
	return typeof window !== 'undefined' && window.location.hostname.endsWith('.scanopy.net')
		? '; domain=.scanopy.net'
		: '';
}

export function getCookie(name: string): string | null {
	if (typeof document === 'undefined') return null;
	const match = document.cookie.match(new RegExp('(^| )' + name + '=([^;]+)'));
	return match ? decodeURIComponent(match[2]) : null;
}

export function setCookie(name: string, value: string, days: number) {
	if (typeof document === 'undefined') return;
	const expires = new Date(Date.now() + days * 864e5).toUTCString();
	document.cookie = `${name}=${encodeURIComponent(value)}; expires=${expires}; path=/${cookieDomain()}; SameSite=Lax`;
}

export function deleteCookie(name: string) {
	if (typeof document === 'undefined') return;
	document.cookie = `${name}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/${cookieDomain()}; SameSite=Lax`;
}
