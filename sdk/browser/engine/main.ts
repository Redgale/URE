// The part of URE's browser that loads pages: Scramjet without a service worker, over a wisp server. It has no interface of its own.
// URE says which tabs there are and which are shown, and is told what became of them.
import { host, type Kept } from "./host";
import { Controller, type TabHost } from "./proxy/controller";
import { canScriptChildFrames, detectFrameMode } from "./proxy/env";
import { Tab } from "./tabs";

type Start = { t: "start"; wisp: string; kept: Kept };
type Command =
	| { t: "open"; id: string; url: string }
	| { t: "load"; id: string; url: string }
	| { t: "back" | "forward" | "reload" | "stop" | "close"; id: string }
	/** `id` leaves `width` free at its left, where URE draws or `side` is, below `top`. */
	| { t: "show"; id: string | null; side: string | null; width: number; top: number }
	| { t: "wisp"; url: string }
	| { t: "forget" };

const style = `html, body { margin: 0; height: 100%; overflow: hidden; background: #fff; }
.pane { position: absolute; inset: 0; visibility: hidden; background: #fff; }
.pane.shown { visibility: visible; }
.frame { border: 0; width: 100%; height: 100%; display: block; }`;

export class Browser {
	tabs = new Map<string, Tab>();
	private main: Tab | null = null;
	private opened = 0;
	private told = new Map<string, string>();
	private icons = new Map<string, string | null>();
	private waiting = new Set<Tab>();

	constructor(private ctrl: Controller) {
		ctrl.tabs = () => [...this.tabs.values()] as TabHost[];
		ctrl.transport.onstatus = (state, detail) => host.send({ t: "wisp", state, detail });
		setInterval(() => ctrl.persistStorage(), 3000);
		// the keyboard is for the page that is shown, unless that is in the sidebar and was clicked
		addEventListener("focus", () => setTimeout(() => this.focusPage()));
		addEventListener("keydown", (e) => this.shortcut({ key: e.key, ctrl: e.ctrlKey || e.metaKey, alt: e.altKey, shift: e.shiftKey }) && e.preventDefault());
	}

	private focusPage() {
		const at = document.activeElement;
		if (document.hasFocus() && (!at || at === document.body || !at.closest(".shown"))) this.main?.frame?.focus();
	}

	add(id: string): Tab {
		const tab = new Tab(id, this, this.ctrl);
		this.tabs.set(id, tab);
		document.body.append(tab.pane);
		return tab;
	}

	/** A page opens a tab. */
	newTab(_url: null, { background, after }: { background: boolean; after: Tab }): Tab {
		const id = `page-${++this.opened}`;
		host.send({ t: "opened", id, after: after.id, background });
		return this.add(id);
	}

	tabUpdated(tab: Tab) {
		// one message for everything that changes at once
		if (this.waiting.has(tab)) return;
		this.waiting.add(tab);
		queueMicrotask(() => {
			this.waiting.delete(tab);
			if (this.tabs.get(tab.id) !== tab) return;
			this.fetchIcon(tab.icon);
			const m = {
				t: "tab", id: tab.id, url: tab.url, title: tab.title, icon: (tab.icon && this.icons.get(tab.icon)) || null,
				loading: tab.loading, back: tab.canGoBack, forward: tab.canGoForward, error: tab.error?.message ?? null,
			};
			const text = JSON.stringify(m);
			if (this.told.get(tab.id) === text) return;
			this.told.set(tab.id, text);
			host.send(m);
		});
	}

	/** URE has another origin and cannot open this one's blobs: it gets the picture itself. */
	private async fetchIcon(url: string | null) {
		if (!url || this.icons.has(url)) return;
		this.icons.set(url, null);
		try {
			const b = await (await fetch(url)).blob();
			if (b.size > 256 * 1024 || !b.size) return;
			const data = await new Promise<string>((ok, no) => {
				const r = new FileReader();
				r.onload = () => ok(r.result as string);
				r.onerror = no;
				r.readAsDataURL(b);
			});
			this.icons.set(url, data);
			for (const t of this.tabs.values()) if (t.icon === url) this.tabUpdated(t);
		} catch {
			/* a page without a picture */
		}
	}

	shortcut(e: { key: string; ctrl: boolean; alt: boolean; shift: boolean }): boolean {
		const k = e.key.toLowerCase();
		const ours = (e.ctrl && ["t", "w", "l", "r", "d", "h", "tab"].includes(k) && !(e.shift && k === "r")) || (e.alt && ["t", "w", "d", "arrowleft", "arrowright"].includes(k)) || k === "f5" || k === "f6"
			// URE's own, for its windows
			|| (e.alt && e.shift);
		if (ours) host.send({ t: "key", key: e.key, ctrl: e.ctrl, alt: e.alt, shift: e.shift });
		return ours;
	}

	run(c: Command) {
		switch (c.t) {
			case "open":
				return void this.add(c.id).load(c.url);
			case "show": {
				this.main = (c.id && this.tabs.get(c.id)) || null;
				for (const t of this.tabs.values()) {
					const side = t.id === c.side;
					t.pane.classList.toggle("shown", side || t.id === c.id);
					t.pane.style.left = side ? "0" : `${c.width}px`;
					t.pane.style.top = side ? `${c.top}px` : "0";
					t.pane.style.right = side ? "auto" : "0";
					t.pane.style.width = side ? `${c.width}px` : "auto";
				}
				this.focusPage();
				return;
			}
			case "wisp":
				return void this.ctrl.transport.setWisp(c.url).catch(() => {});
			case "forget":
				return void this.ctrl.clearCookies();
		}
		const tab = this.tabs.get(c.id);
		if (!tab) return;
		switch (c.t) {
			case "load": return void tab.load(c.url);
			case "back": return tab.back();
			case "forward": return tab.forward();
			case "reload": return tab.reload();
			case "stop": return tab.stop();
			case "close":
				this.tabs.delete(c.id);
				this.told.delete(c.id);
				return tab.destroy();
		}
	}
}

async function start({ wisp, kept }: Start) {
	const css = document.createElement("style");
	css.textContent = style;
	document.head.append(css);
	host.kept = kept;
	if (!canScriptChildFrames()) throw new Error("this browser gives every frame an origin of its own here");
	const [ctrl] = await Promise.all([Controller.create(wisp), detectFrameMode()]);
	const browser = new Browser(ctrl);
	const early = queue.splice(0);
	command = (c) => browser.run(c);
	early.forEach(command);
	host.send({ t: "started" });
}

const queue: Command[] = [];
let command = (c: Command) => void queue.push(c);
addEventListener("message", (e) => {
	if (e.source !== parent) return;
	const m = e.data as Start | Command | { t: "subtle"; n: number };
	if (m.t === "subtle") host.answer(m.n, m);
	else if (m.t === "start") start(m).catch((e) => host.send({ t: "failed", why: String(e?.message ?? e) }));
	else command(m);
});
host.send({ t: "ready" });
