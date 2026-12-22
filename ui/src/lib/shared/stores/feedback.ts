import { writable } from 'svelte/store';

export type ToastType = 'error' | 'warning' | 'info' | 'success';

export interface Toast {
	id: string;
	type: ToastType;
	message: string;
	timeout?: number;
	dismissible?: boolean;
	actions?: ToastAction[];
}

export interface ToastAction {
	label: string;
	action: () => void;
	style?: 'primary' | 'secondary';
}

export const toastStore = writable<Toast[]>([]);

let toastIdCounter = 0;

function generateToastId(): string {
	return `toast-${++toastIdCounter}-${Date.now()}`;
}

function addToast(toast: Omit<Toast, 'id'>): string {
	// Deduplicate: skip if an identical toast (same type + message) is already visible
	let existingId: string | undefined;
	toastStore.update((toasts) => {
		const duplicate = toasts.find((t) => t.type === toast.type && t.message === toast.message);
		if (!duplicate) return toasts;
		existingId = duplicate.id;
		// The same message can lead somewhere new, such as the payment page of a second attempt.
		return toasts.map((t) => (t === duplicate ? { ...t, actions: toast.actions } : t));
	});
	if (existingId) {
		return existingId;
	}

	const id = generateToastId();
	const fullToast: Toast = {
		id,
		dismissible: true,
		...toast
	};

	toastStore.update((toasts) => [...toasts, fullToast]);

	// Auto-dismiss if timeout is set
	if (fullToast.timeout && fullToast.timeout > 0) {
		setTimeout(() => {
			dismissToast(id);
		}, fullToast.timeout);
	}

	return id;
}

export function pushError(
	message: string,
	timeout: number = 10000,
	actions?: ToastAction[]
): string {
	console.error(message);
	return addToast({
		type: 'error',
		message,
		timeout,
		actions
	});
}

export function pushWarning(message: string, timeout: number = 10000): string {
	console.warn(message);
	return addToast({
		type: 'warning',
		message,
		timeout
	});
}

export function pushInfo(message: string, timeout: number = 10000): string {
	console.info(message);
	return addToast({
		type: 'info',
		message,
		timeout
	});
}

export function pushSuccess(message: string, timeout: number = 10000): string {
	return addToast({
		type: 'success',
		message,
		timeout
	});
}

export function pushToast(toast: Omit<Toast, 'id'>): string {
	return addToast(toast);
}

export function dismissToast(id: string) {
	toastStore.update((toasts) => toasts.filter((t) => t.id !== id));
}

export function clearAllToasts() {
	toastStore.set([]);
}
