// One tab: its frame, where it has been, and what it loads. From WispX Browser's src/ui/browser.ts, without the interface, which URE draws.
import { REALM, type Controller, type NavInit, type TabHost } from "./proxy/controller";
import { fetchDocument, isPrimeUrl, prepareHtml, primeFrame, writeDocument } from "./proxy/document";
import { Resources } from "./proxy/resources";
import type { Browser } from "./main";

export const NEWTAB = "about:newtab";
const FRAME_ALLOW = ["fullscreen", "autoplay", "clipboard-read", "clipboard-write", "encrypted-media", "gamepad", "picture-in-picture", "screen-wake-lock"].join("; ");
const clientName = () => Math.random().toString(36).slice(2, 10);

export class Tab implements TabHost {
	clientId = "tab-" + clientName();
	frameName = "ure-tab-" + clientName();
	resources: Resources;
	url = NEWTAB;
	title = "New Tab";
	icon: string | null = null;
	loading = false;
	error: { url: string; message: string } | null = null;

	pane: HTMLElement;
	frame: HTMLIFrameElement | null = null;
	/** set when a page window.open()ed this tab; re-applied to every new document */
	openerWin: Window | null = null;
	private navToken = 0;
	/** a navigation is fetching its document; the page on screen is on its way out */
	private navigating = false;
	private entries: string[] = [];
	private index = -1;
	// same-document entries the current page pushed, around our own position in them, and
	// the urls of the entries behind and ahead of us
	private spaBack = 0;
	private spaForward = 0;
	private spaBackUrls: string[] = [];
	private spaForwardUrls: string[] = [];
	/** bumped whenever the page reports a url change (a traversal shows up as one) */
	private urlReports = 0;

	constructor(readonly id: string, private browser: Browser, private ctrl: Controller) {
		this.resources = new Resources(ctrl);
		this.pane = document.createElement("div");
		this.pane.className = "pane";
		this.render();
	}

	// ---- TabHost ----

	navigate(url: string, init: NavInit = {}) {
		this.load(url, init, init.replace || init.reload ? "replace" : "push");
	}

	topWindow() {
		return this.frame?.contentWindow ?? null;
	}

	open(url: string | null, opts: { background?: boolean; opener?: Window; name?: string } = {}) {
		const tab = this.browser.newTab(null, { background: !!opts.background, after: this });
		tab.openerWin = opts.opener ?? null;
		// window.open(url, "name"): the tab's window has that name (for the page too), and
		// later lookups by it find this tab
		if (opts.name) tab.frameName = opts.name;
		const win = tab.pristineWindow();
		if (url) tab.navigate(url);
		else {
			// about:blank popup the opener will document.write() into
			tab.revealFrame();
			tab.setDisplay("about:blank", "about:blank");
		}
		return win;
	}

	loaded() {
		// a late report from the page being replaced (its 4s fallback timer, say)
		if (this.navigating) return;
		if (this.loading) this.setLoading(false);
		this.finishRetiring();
	}

	historyPushed() {
		this.spaBack++;
		this.spaForward = 0;
		// (called before the push's urlChanged, so this is the url being left)
		this.spaBackUrls.push(this.url);
		this.spaForwardUrls = [];
	}

	urlChanged(realUrl: string) {
		this.urlReports++;
		if (this.index >= 0) this.entries[this.index] = realUrl;
		this.url = realUrl;
		this.render();
	}

	titleChanged(title: string) {
		this.title = title.trim() || this.hostLabel();
		this.render();
	}

	iconChanged(url: string | null) {
		this.icon = url;
		this.render();
	}

	shortcut(e: { key: string; ctrl: boolean; alt: boolean; shift: boolean }) {
		return this.browser.shortcut(e);
	}

	// ---- frames ----

	private makeFrame() {
		const f = document.createElement("iframe");
		f.name = this.frameName;
		// tabs have all of these from this page anyway; where it was opened from a file, naming them takes them away
		if (self.origin !== "null") f.setAttribute("allow", FRAME_ALLOW);
		f.className = "frame";
		f.addEventListener("load", () => this.onFrameLoad(f));
		this.pane.append(f);
		return f;
	}

	/** The tab's window right now (window.open() hands this to the opener). */
	pristineWindow(): Window {
		this.frame ??= this.makeFrame();
		const win = this.frame.contentWindow!;
		this.ctrl.adopt(win, this, { isTabTop: true, clientId: this.clientId });
		return win;
	}

	/** One iframe per tab for its whole life, so WindowProxy references stay valid. */
	private async freshWindow(): Promise<any> {
		this.frame ??= this.makeFrame();
		this.ctrl.release(this.frame.contentWindow);
		return primeFrame(this.frame);
	}

	/** The document is gone from the pane (new tab page, error page): free what it held. */
	private dropDocument() {
		if (this.frame) this.ctrl.release(this.frame.contentWindow);
		this.finishRetiring();
		this.resources.clear();
		this.resources = new Resources(this.ctrl);
	}

	/** the previous document's resources, still lendable while the new one loads */
	private retiring: { res: Resources; timer: any } | null = null;

	/** A new document is going in: its resources become the tab's; the old ones go soon. */
	private adoptResources(next: Resources) {
		this.finishRetiring();
		const old = this.resources;
		this.resources = next;
		if (old === next) return;
		// nothing displays the old document any more, but the new one's lazy loads (images,
		// icons, frames) can still borrow from it until it has loaded
		this.retiring = { res: old, timer: setTimeout(() => this.finishRetiring(), 15_000) };
	}

	private finishRetiring() {
		if (!this.retiring) return;
		clearTimeout(this.retiring.timer);
		this.resources.detach();
		this.retiring.res.clear();
		this.retiring = null;
	}

	private onFrameLoad(f: HTMLIFrameElement) {
		if (f !== this.frame) return;
		const win: any = f.contentWindow;
		let href = "";
		try {
			href = win.location.href;
		} catch {
			// an image/pdf/text blob we showed, which is cross-origin at an opaque origin
			if (!this.navigating) this.setLoading(false);
			return;
		}
		if (isPrimeUrl(href)) return;
		const written = Object.prototype.hasOwnProperty.call(win, REALM) && win[REALM].written;
		if (!written && this.ctrl.isVirtual(href)) {
			// a navigation escaped interception and hit our host. recover.
			this.load(href, {}, "push");
			return;
		}
		// our own documents, or a blob the browser shows by itself (image, pdf, text)
		if ((written || href.startsWith("blob:")) && !this.navigating) this.setLoading(false);
	}

	// ---- navigation ----

	/** url: a real url, or a virtual one coming from inside a page */
	async load(url: string, init: NavInit = {}, mode: "push" | "replace" | "none" = "push") {
		if (url === NEWTAB || url === "about:blank" || url === "") {
			this.navToken++;
			this.navigating = false;
			this.showNewTab();
			this.commit(NEWTAB, mode);
			return;
		}
		const virtual = this.ctrl.isVirtual(url) ? url : this.ctrl.virtualFor(url);
		const real = this.ctrl.unrewrite(virtual);
		const token = ++this.navToken;
		this.navigating = true;
		const settled = () => token === this.navToken && (this.navigating = false);
		this.error = null;
		const before = this.url;
		this.setDisplay(real, this.title);
		this.setLoading(true);

		// the new document gets its own blob cache, borrowing whatever it can from the current
		// one (same-site pages share scripts, styles, images). the current page keeps using its
		// own until the new one replaces it
		const next = new Resources(this.ctrl, this.resources);
		const abandon = () => next.clear();

		try {
			const fetched = await fetchDocument(this.ctrl, this, virtual, init);
			if (fetched.kind === "other") next.own(fetched.blobUrl);
			if (token !== this.navToken) return abandon();
			if (fetched.kind === "download") {
				settled();
				abandon();
				this.setLoading(false);
				// the page is still the one from before
				this.setDisplay(before, this.title);
				return;
			}
			const finalReal = this.ctrl.unrewrite(fetched.url);
			if (fetched.kind === "other") {
				settled();
				this.frame ??= this.makeFrame();
				this.ctrl.release(this.frame.contentWindow);
				this.frame.contentWindow!.location.replace(fetched.blobUrl);
				this.icon = null;
				this.title = decodeURIComponent(new URL(finalReal).pathname.split("/").pop() || finalReal);
				this.adoptResources(next);
			} else {
				const html = await prepareHtml(this.ctrl, next, fetched.html, {
					clientUrl: fetched.url,
					clientId: this.clientId,
				});
				if (token !== this.navToken) return abandon();
				const win = await this.freshWindow();
				if (token !== this.navToken) return abandon();
				settled();
				this.icon = null;
				this.title = this.hostLabel(finalReal);
				if (this.openerWin) Object.defineProperty(win, "opener", { value: this.openerWin, writable: true, configurable: true });
				// commit first: the new document reports its url while being written
				this.commit(finalReal, mode);
				// and it resolves its resources while being written, so they must be in place
				this.adoptResources(next);
				writeDocument(this.ctrl, this, win, fetched.url, html, {
					initHeaders: fetched.headers,
					history: this.ctrl.handler.trackedClients.get(this.clientId)?.history ?? [],
					isTabTop: true,
					clientId: this.clientId,
				});
			}
			this.showFrame();
			if (fetched.kind === "other") this.commit(finalReal, mode);
		} catch (e: any) {
			abandon();
			if (token !== this.navToken) return;
			settled();
			
			this.showError(real, e?.message || String(e));
		}
	}

	private commit(realUrl: string, mode: "push" | "replace" | "none") {
		this.spaBack = this.spaForward = 0;
		this.spaBackUrls = [];
		this.spaForwardUrls = [];
		if (mode === "push") {
			this.entries.splice(this.index + 1, Infinity, realUrl);
			this.index = this.entries.length - 1;
		} else if (mode === "replace") {
			if (this.index < 0) this.index = 0;
			this.entries[this.index] = realUrl;
		}
		this.url = realUrl;
		this.render();
	}

	get canGoBack() {
		return this.spaBack > 0 || this.index > 0;
	}
	get canGoForward() {
		return this.spaForward > 0 || this.index < this.entries.length - 1;
	}

	/**
	 * Step through the page's own (pushState) entries. Some windows can't traverse their
	 * session history (an about:blank window its opener wrote this app into); if the page
	 * reports no url change, load the url that entry had instead.
	 */
	private traverse(delta: -1 | 1) {
		const win = this.frame!.contentWindow!;
		const [from, to] = delta < 0 ? [this.spaBackUrls, this.spaForwardUrls] : [this.spaForwardUrls, this.spaBackUrls];
		const target = from.pop();
		to.push(this.url);
		if (delta < 0) this.spaBack--, this.spaForward++;
		else this.spaForward--, this.spaBack++;
		const reports = this.urlReports;
		const token = this.navToken;
		try {
			win.history.go(delta);
		} catch {}
		setTimeout(() => {
			if (this.urlReports === reports && this.navToken === token && target && target !== this.url)
				this.load(target, {}, "replace");
		}, 300);
	}

	back() {
		if (this.url !== NEWTAB && this.spaBack > 0 && this.frame?.contentWindow) return this.traverse(-1);
		if (this.index > 0) {
			this.index--;
			this.load(this.entries[this.index], {}, "none");
		}
	}

	forward() {
		if (this.url !== NEWTAB && this.spaForward > 0 && this.frame?.contentWindow) return this.traverse(1);
		if (this.index < this.entries.length - 1) {
			this.index++;
			this.load(this.entries[this.index], {}, "none");
		}
	}

	reload() {
		if (this.url === NEWTAB) return;
		this.load(this.error?.url ?? this.url, {}, "replace");
	}

	stop() {
		this.navToken++;
		this.navigating = false;
		try {
			this.frame?.contentWindow?.stop();
		} catch {}
		this.setLoading(false);
		this.setDisplay(this.url, this.title);
	}

	// ---- display ----

	hostLabel(url = this.url) {
		try {
			return new URL(url).hostname || url;
		} catch {
			return url;
		}
	}

	setDisplay(url: string, title: string) {
		this.url = url;
		this.title = title;
		this.render();
	}

	setLoading(v: boolean) {
		this.loading = v;
		this.render();
	}

	private clearPane(keepFrame: boolean) {
		for (const el of [...this.pane.children]) {
			if (keepFrame && el === this.frame) continue;
			el.remove();
		}
		if (!keepFrame) this.frame = null;
	}

	showNewTab() {
		this.dropDocument();
		this.clearPane(false);
		this.error = null;
		this.loading = false;
		this.title = "New Tab";
		this.icon = null;
		this.render();
	}

	private showFrame() {
		this.clearPane(true);
	}

	revealFrame() {
		this.clearPane(true);
	}

	private showError(url: string, message: string) {
		this.error = { url, message };
		this.loading = false;
		this.dropDocument();
		this.clearPane(false);
		this.title = this.hostLabel(url);
		this.url = url;
		this.render();
	}

	/** The host draws tabs, the new tab page and errors: it only needs to know. */
	render() {
		this.browser.tabUpdated(this);
	}

	destroy() {
		this.navToken++;
		if (this.frame) this.ctrl.release(this.frame.contentWindow);
		this.pane.remove();
		this.finishRetiring();
		this.resources.clear();
		this.ctrl.forgetClient(this.clientId);
		this.openerWin = null;
	}
}

