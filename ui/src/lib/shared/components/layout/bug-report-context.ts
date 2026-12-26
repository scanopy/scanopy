import {
	bugReportLogCommand,
	copyLogCommand,
	type DaemonOS,
	type LogCopyMessages
} from '#lib/features/daemons/utils.ts';
import type { components } from '#lib/api/schema';
import type { InstallMethod, ServerOs } from '#lib/features/billing/queries.ts';
import type { DiscoveryUpdatePayload } from '#lib/features/discovery/types/api.ts';
import { diagnoseCommands, type CliSource } from '#lib/shared/components/setup/setup-method.ts';
import { installFailures } from '#lib/shared/stores/metadata.ts';
import { VERSION } from '#lib/version.ts';
import {
	common_unknown,
	support_reportBugCopyDaemonHint,
	support_reportBugCopyRunHint,
	support_reportBugEmailBody,
	support_reportBugEmailSubject,
	support_reportBugErrorCopyHint,
	support_reportBugErrorEmailBody,
	support_reportBugErrorEmailSubject,
	support_reportBugErrorPasteHint,
	support_reportBugErrorStep,
	support_reportBugInstallCopyHint,
	support_reportBugInstallEmailSubject,
	support_reportBugInstallPasteHint,
	support_reportBugInstallStep,
	support_reportBugLogStep,
	support_reportBugPasteHint,
	support_reportBugServerCopyHint,
	support_reportBugServerEmailBody,
	support_reportBugServerEmailSubject,
	support_reportBugServerLogStep
} from '#lib/paraglide/messages.js';

/** What a bug report attaches, and so what its first step has the user copy. */
export type BugReportContext =
	| {
			type: 'Daemon';
			/** The daemon whose log the report attaches. */
			daemonId: string | null | undefined;
			/** The run to report, by id, for a link that carries only the id. */
			runId?: string | null;
			/** The run to report, for a view that already holds it. Read in place of `runId`. */
			payload?: DiscoveryUpdatePayload | null;
			/**
			 * The command that prints the log, for a caller that knows more than the daemons list:
			 * the install checklist knows Docker and a custom log path before the daemon connects.
			 * Read in place of the daemon and run.
			 */
			log?: { os: DaemonOS; print: string } | null;
	  }
	| {
			type: 'Server';
			os: ServerOs;
			method: InstallMethod;
			/** The command that prints the server's log. */
			print: string;
	  }
	| {
			/** An install stopped with a failure that is a bug. The report carries the install's report. */
			type: 'Install';
			target: components['schemas']['InstallTarget'];
			report: components['schemas']['InstallReport'];
			/** The host's OS, where the setup or the daemon names it. */
			os?: DaemonOS | null;
			/** Where the install got the CLI from, where the setup names it. */
			cli?: CliSource | null;
	  }
	| {
			/** A part of the page failed to render. The report carries the error itself. */
			type: 'UiError';
			error: Omit<App.Error, 'status'>;
			/** Where the error happened: the path and the tab. */
			page: string;
	  };

/** The daemon and run a `Daemon` report resolves to, from the queries the modal holds. */
export interface ResolvedDaemon {
	daemon: { name: string; os?: DaemonOS | null; version?: string | null } | null;
	run: { session_id: string; daemon_version?: string | null } | null;
}

/** What the modal shows for a context: the first step, its code block, and the email. */
export interface BugReportDetails {
	stepTitle: string;
	hint: string;
	code: string;
	language: string;
	/** Commands that each save a file for the report to attach, run on the host the report is about. */
	attachCommands?: string[];
	pasteHint: string;
	mailSubject: string;
	mailBody: string;
}

/** Stack lines kept in a UI error's details: enough to find the component, short enough to mail. */
const STACK_LINES = 8;

/**
 * What SvelteKit hands a boundary for a thrown value: its message and stack. Kit passes every
 * render error through `handleError` before a boundary sees it, so this is the only point that
 * has the thrown value itself.
 */
export function appErrorFrom(error: unknown): Omit<App.Error, 'status'> {
	return error instanceof Error
		? { message: error.message, stack: error.stack }
		: { message: String(error) };
}

/** A UI error as text: its message, the top of its stack, the version and the page. */
export function uiErrorDetails(error: Omit<App.Error, 'status'>, page: string): string {
	const message = error.message;
	const stack = error.stack
		? error.stack
				.split('\n')
				.filter((line) => line.trim() && !line.includes(message))
				.slice(0, STACK_LINES)
				.join('\n')
		: '';
	return [
		message,
		...(stack ? [stack] : []),
		'',
		`Scanopy version: ${VERSION}`,
		`Page: ${page}`
	].join('\n');
}

export function bugReportDetails(
	context: BugReportContext,
	resolved: ResolvedDaemon,
	messages: LogCopyMessages
): BugReportDetails {
	switch (context.type) {
		case 'UiError': {
			const code = uiErrorDetails(context.error, context.page);
			return {
				stepTitle: support_reportBugErrorStep(),
				hint: support_reportBugErrorCopyHint(),
				code,
				language: 'text',
				pasteHint: support_reportBugErrorPasteHint(),
				mailSubject: support_reportBugErrorEmailSubject(),
				mailBody: support_reportBugErrorEmailBody({ details: code })
			};
		}
		case 'Install': {
			const { outcome } = context.report;
			const attachCommands =
				context.target !== 'agent' &&
				outcome.type === 'failed' &&
				installFailures.getMetadata(outcome.failure.type).bug
					? diagnoseCommands(context.target, context.os ?? null, context.cli ?? null)
					: undefined;
			const code = [
				`Install: ${context.target}`,
				`Stage: ${context.report.stage}`,
				`Failure: ${outcome.type === 'failed' ? outcome.failure.type : common_unknown()}`,
				`Reported at: ${context.report.at}`,
				`Scanopy version: ${VERSION}`
			].join('\n');
			return {
				stepTitle: support_reportBugInstallStep(),
				hint: support_reportBugInstallCopyHint(),
				code,
				language: 'text',
				attachCommands,
				pasteHint: support_reportBugInstallPasteHint(),
				mailSubject: support_reportBugInstallEmailSubject(),
				mailBody: support_reportBugErrorEmailBody({ details: code })
			};
		}
		case 'Server':
			return {
				stepTitle: support_reportBugServerLogStep(),
				hint: support_reportBugServerCopyHint(),
				code: copyLogCommand(context.os, context.print, messages),
				language: 'bash',
				pasteHint: support_reportBugPasteHint(),
				mailSubject: support_reportBugServerEmailSubject(),
				mailBody: support_reportBugServerEmailBody({ os: context.os, method: context.method })
			};
		case 'Daemon': {
			const { daemon, run } = resolved;
			const log = context.log
				? {
						command: copyLogCommand(context.log.os, context.log.print, messages),
						runScoped: false
					}
				: bugReportLogCommand(daemon, run, messages);
			const daemonName = daemon?.name ?? common_unknown();
			return {
				stepTitle: support_reportBugLogStep(),
				hint: log.runScoped ? support_reportBugCopyRunHint() : support_reportBugCopyDaemonHint(),
				code: log.command,
				language: 'bash',
				pasteHint: support_reportBugPasteHint(),
				mailSubject: support_reportBugEmailSubject({ daemon: daemonName }),
				mailBody: support_reportBugEmailBody({
					serverVersion: VERSION,
					daemon: daemonName,
					daemonVersion: run?.daemon_version ?? daemon?.version ?? common_unknown(),
					run: run?.session_id ?? common_unknown()
				})
			};
		}
	}
}
