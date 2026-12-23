// URE's side of the browser: the page around this frame. It has another origin, so there are only messages between the two.
// URE trusts nothing that comes from here, as pages of the web run in this frame.

/** What URE kept in the user's folder from the last time, sent with the first message. */
export type Kept = { cookies?: string; storage?: Record<string, string> };

type Answer = { value?: unknown; error?: { name: string; message: string } };
let asked = 0;
const waiting = new Map<number, (a: Answer) => void>();

export const host = {
	kept: {} as Kept,
	send(message: Record<string, unknown>, transfer: Transferable[] = []) {
		parent.postMessage(message, "*", transfer);
	},
	/** WebCrypto, which browsers only give to secure contexts. Keys stay with URE and are numbers here. */
	subtle(op: string, args: unknown[]): Promise<Answer> {
		const n = ++asked;
		return new Promise((ok) => {
			waiting.set(n, ok);
			try {
				host.send({ t: "subtle", n, op, args });
			} catch (e) {
				host.answer(n, { error: { name: "TypeError", message: String((e as Error).message) } });
			}
		});
	},
	answer(n: number, a: Answer) {
		waiting.get(n)?.(a);
		waiting.delete(n);
	},
};
