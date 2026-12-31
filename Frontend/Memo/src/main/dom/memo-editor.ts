/**
 * @prettier
 *
 * Component for editing a memo
 */

import * as db from "./memo_db.js";
import konsole from "./console_log.js";
import * as server_comm from "./server_comm.js";
import {GroupList, HasType, IdName, Memo, PasswordThen, Undef} from "./memo_interfaces.js";
import {raspandac} from "./events.js";
import * as events from "./events.js";
import "./img-inline-svg.js";
import "./group-list.js";
import {markdown_notes_css, presentation_css} from "./presentation_css.js";
import "./theme-list.js";
import { current_theme } from "./theme.js";
import * as memo_processing from "./memo_processing.js";
import {alignedText, digestMessage} from "./util.js";
import { promptPassword} from "./password.js";
import { current_position } from "./location.js";
import { clipboard_images } from "./clipboard-images.js";
// @ts-ignore
import {has_encrypted_segments, memo_decrypt, memo_encrypt, memo_graph_svg, process_markdown,} from "../pkg/organizator_wasm.js";
import {MemoGroupList} from "./group-list";
import {wasm_ready} from "./wasm.js";

/// The characters that mark the part of a memo to be encrypted. What is between them is what the
/// password is asked for.
const ENCRYPTED_PART = "「";
const ENCRYPTED_PART_END = "」";

/// The element holding the link graph shown above a memo while the sharing panel is open.
const MEMO_GRAPH_ID = "memo_link_graph";

/// The colour of a toolbar button that is switched on, matching the graph button on the search
/// screen. The theme's link colour is used rather than a fixed value so both stay the same colour.
const ACTIVE_TOOLBAR_COLOR = "var(--memo-link, steelblue)";

/// The colour of a toolbar button whose work is still being done, before its display is ready.
const PENDING_TOOLBAR_COLOR = "orange";

const template = `
    <style>
      :host {
        height: 100%;
        display: flex;
        flex: 1;
      }
      #editing {
        display: flex;
        flex-flow: column;
        flex: 1;
      }
      /* The textarea takes the theme's colours and type, so writing on Paper looks like reading
         on it. Only those: a textarea is plain text, so nothing of a theme's layout can apply
         here. The fallbacks are the values this file used to hard-code, which is what a page that
         never loaded themes.css still gets (the tests, and the app before the stylesheet). */
      #source {
        resize: none;
        width: 100%;
        min-height: 20px;
        padding: 5px;
        overflow: scroll;
        box-sizing: border-box;
        flex: 1;
        font-size: var(--memo-font-size, 16px);
        font-family: var(--memo-font, sans-serif);
        background-color: var(--memo-bg, #1F1F1F);
        color: var(--memo-fg, white);
      }
      * {
        font-family: sans-serif;
        background-color: #1F1F1F;
        color: white;
      }
      /* The memo follows the theme; the app around it — toolbars, status line, this row — does
         not. The variables are set on <html> by src/html/themes.css: a shadow root is a boundary
         for selectors, but custom properties inherit across it, which is the whole mechanism.

         The selector names #presentation * and not just #presentation: the * rule above puts a
         background and a colour on every element in here, so a rule on the container alone would
         leave every heading, cell and paragraph dark grey. */
      #presentation,
      #presentation * {
        background-color: var(--memo-bg, #1F1F1F);
        color: var(--memo-fg, white);
        font-family: var(--memo-font, sans-serif);
      }
      #presentation {
        padding: 0;
        flex: 1;
        margin-top: 10px;
        /* Size on the container rather than on everything inside it: headings are sized in em,
           so setting it on each element would flatten them all to the body size. */
        font-size: var(--memo-font-size, 1rem);
        line-height: var(--memo-line-height, normal);
        /* And no max-width: the memo takes the whole width, whatever the theme. A narrower column
           with the margins around it was tried — it is what a reading theme usually does — and it
           is not wanted here, so no variable offers it. */
      }
      /* The graph is a box of its own while the sharing panel is open; the header's separator
         line would be a second line above it, and the gap a margin between two boxes. */
      #edit_meta:has(+ #presentation > #${MEMO_GRAPH_ID}) {
        border-bottom: none;
      }
      #presentation:has(> #${MEMO_GRAPH_ID}) {
        margin-top: 0;
      }
      #${MEMO_GRAPH_ID} {
        margin: 0 0 10px 0;
        padding: 5px;
        border: 1px solid var(--memo-border, grey);
        border-radius: 4px;
        background-color: var(--memo-bg, #1F1F1F);
        overflow-x: auto;
      }
      #${MEMO_GRAPH_ID} svg {
        display: block;
        max-width: 100%;
        height: auto;
        margin: 0 auto;
      }
      /* Graphviz writes its own black/white palette; the memo's theme colours win here. */
      #${MEMO_GRAPH_ID} svg g.node {
        cursor: pointer;
      }
      #${MEMO_GRAPH_ID} svg g.node path,
      #${MEMO_GRAPH_ID} svg g.node polygon {
        fill: var(--memo-bg, #1F1F1F);
        stroke: var(--memo-fg, white);
      }
      /* The memo that is open is outlined and lettered in green, on the same background as its
         neighbours, so it stands out without changing the rest of the graph. */
      #${MEMO_GRAPH_ID} svg g.node.current {
        cursor: default;
      }
      #${MEMO_GRAPH_ID} svg g.node.current path,
      #${MEMO_GRAPH_ID} svg g.node.current polygon {
        fill: var(--memo-bg, #1F1F1F);
        stroke: green;
        stroke-width: 2.5px;
      }
      #${MEMO_GRAPH_ID} svg g.node.current text {
        fill: green;
        font-weight: bold;
      }
      #${MEMO_GRAPH_ID} svg g.edge path {
        stroke: var(--memo-fg, white);
      }
      #${MEMO_GRAPH_ID} svg g.edge polygon {
        fill: var(--memo-fg, white);
        stroke: var(--memo-fg, white);
      }
      #${MEMO_GRAPH_ID} svg text {
        fill: var(--memo-fg, white);
        /* Match the font Graphviz measured the node boxes with. The presentation's theme font
           can be wider (Georgia on Paper), which made long titles spill out of their boxes. */
        font-family: Arial, "Liberation Sans", sans-serif;
        font-size: 12px;
      }
      #presentation del {
        color: var(--memo-del, gray);
      }
      #presentation  a {
        color: var(--memo-link, steelblue);
      }
      #presentation img {
        max-width: 100%;
      }
      #presentation pre {
        background-color: var(--memo-pre-bg, #1F1F1F);
      }
      #presentation pre code {
        color: var(--memo-code, yellow);
      }
      #container {
        position: relative;
        margin: 5px 2px 10px 2px;
        padding: 1px 2px 1px 5px;
        border-radius: 10px;
        display: flex;
        flex-flow: column;
        flex: 1;
      }
      #expand_img {
        position: absolute;
        top: 0;
        right: 0;
        border-radius: 10px;
      }
      /* A row of buttons, laid out as flex rather than as words in a sentence: inline flow puts a
         space between each pair of them, off the whitespace between the tags in the template, and
         that space is what pushed the last button onto a second row on a phone. Flex items have no
         such gaps. */
      nav#toolbar, nav#edit_toolbar {
        display: flex;
        align-items: center;
      }
      nav img, img-inline-svg {
        /* 48px of button, or a little less when the screen is narrower than the row — eight of
           them have to stay on one line on a phone, and the ones in the middle of the scale are
           still a comfortable thing to tap. */
        width: min(48px, 11.5vw);
        /* And never squeezed: a button that is not square reads as a mistake. If a screen is so
           narrow that they do not fit, they wrap as they always did rather than being flattened. */
        flex: 0 0 auto;
      }
      #memo_id {
        margin-left: 0.4rem;
        min-width: 0;
        overflow: hidden;
        color: var(--memo-del, gray);
        font-size: 0.85rem;
        font-variant-numeric: tabular-nums;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      #modal_password {
        position: fixed;
        top: 0;
        bottom: 0;
        left: 0;
        right: 0;
        width: 100%;
        height: 100%;
        backdrop-filter: blur(2px);
        justify-content: center;
        background-color: rgb(0,0,0,0.3);
        display: none;
      }
      #password_dialog {
        display: inline-block;
        width: 300px;
        margin: 0 auto 0 auto;
        border-radius: 10px;
        box-shadow: 5px 5px #101010;
        position: absolute;
        top: 150px;
        left:0;
        right: 0;
        background-color: #383838;
        padding: 0 10px 0 10px;
        opacity: 1;
      }
      #password_dialog * {
        background-color: #383838;
      }
      #password_dialog footer {
        text-align: right;
      }
      #password_dialog input {
        font-size: 16px;
        border-radius: 5px;
      }
      #password {
        width: 100%;
      }
      #edit_meta {
        display: flex;
        justify-content: space-between;
      }
      #edit_meta:has(+ #presentation) {
        border-bottom: 1px solid white;
      }
      #presentation table, #presentation th, #presentation td {
        border: 1px solid var(--memo-border, grey);
        border-collapse: collapse;
      }
      #presentation th, #presentation td {
        padding: 3px;
      }
      #presentation p {
/*
        overflow-wrap: anywhere;
        word-break: break-all;
*/
      }
      #status {
        padding: 2px;
        /* a report is one line per memo that was left behind */
        white-space: pre-line;
      }
      
      div[data-gen="barcode"] {
        text-align: center;
      }
      div[data-gen="barcode-text"] {
        text-align: center;
      }
      
      div[data-gen="barcode128"], div[data-gen="barcode39"], div[data-gen="barcode13"] {
        text-align: center;
      }
      ${presentation_css("#presentation ")}
      /* A quote is a bar down its side and a list is indented, the same as in the calendar's notes:
         a memo and an odate note are markdown through the same renderer, and they should not read
         as two dialects. The Links theme's own boxes are safe from this — its selectors carry a
         class more than these do, so its padding and margins still have the last word on a list of
         links. */
      ${markdown_notes_css("#presentation ")}
      /* The compact link display, and it belongs to the Links theme alone: these are the only
         rules in this file that name a list, so every other theme lays lists out exactly as the
         app always has. Each top-level list that holds a link becomes a box, and the list's first
         item becomes the box's title — one box per group of links, packed across the width. Only
         top-level lists: a nested one stays inside its box rather than becoming a box of its own.
         A list of plain text stays a list even here.

         Keyed off this element's own attribute rather than the page's: the :host-context()
         selector would read the page directly, and Firefox does not have it. _follow_theme keeps
         the attribute in step. */
      :host([data-theme="links"]) #presentation > ul:has(a),
      :host([data-theme="links"]) #presentation > ol:has(a) {
        display: inline-block;
        vertical-align: top;
        position: relative;
        min-width: 7em;
        max-width: 20em;
        margin: 0 6px 6px 0;
        /* Room at the top for the title bar, which is taken out of the flow. */
        padding: 2em 0.5em 0.4em 0.5em;
        border: 1px solid var(--memo-border, grey);
        border-radius: 4px;
        line-height: 1.25;
        list-style: none;
      }
      :host([data-theme="links"]) #presentation > ul:has(a) > li,
      :host([data-theme="links"]) #presentation > ol:has(a) > li {
        list-style: none;
        /* Air between the links: a box of them is read by scanning down it. (The title above them
           keeps its own padding — that rule is the more specific of the two.) */
        padding: 2px 0;
      }
      :host([data-theme="links"]) #presentation > ul:has(a) > li:first-child,
      :host([data-theme="links"]) #presentation > ol:has(a) > li:first-child {
        position: absolute;
        left: 0;
        right: 0;
        top: 0;
        padding: 2px 4px;
        text-align: center;
        font-weight: bold;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
        background-color: var(--memo-group-title-bg, #333);
        color: var(--memo-group-title-fg, white);
      }
      /* Links inside a box only: a link in a sentence is still a link in a sentence, and making
         every one of them a block would break the prose around it into pieces. */
      :host([data-theme="links"]) #presentation > ul:has(a) a,
      :host([data-theme="links"]) #presentation > ol:has(a) a {
        display: block;
        text-decoration: none;
      }
      /* The link under the pointer, banded in the theme's highlight colour — the arrangement at
         list.organizator.ro. It is the whole width of the box, since the link fills it.

         Only where there is a pointer to hover with: on a touch screen a hover style is applied
         by the first tap, and a link that has to be tapped twice is worse than no band at all. */
      @media (hover: hover) {
        :host([data-theme="links"]) #presentation > ul:has(a) a:hover,
        :host([data-theme="links"]) #presentation > ol:has(a) a:hover {
          background-color: var(--memo-link-hover-bg, yellow);
          color: var(--memo-link-hover-fg, black);
        }
      }
    </style>
    
    <div id="container">
      <nav id="toolbar">
        <img-inline-svg id="memo_list_button" src="/images/ic_search_48px.svg" title="search memos"></img-inline-svg>
        <img-inline-svg id="password_button" src="/images/vpn_key-white-48dp.svg" title="password"></img-inline-svg>
        <img-inline-svg id="encryption_button" src="/images/ic_lock_open_48px.svg" title="memo is not encrypted"></img-inline-svg>
        <img-inline-svg id="edit_button" src="/images/ic_create_48px.svg" title="toggle edit/view"></img-inline-svg>
        <img-inline-svg id="sharing_button" src="/images/ic_people_48px.svg" title="show sharing status"></img-inline-svg>
        <img-inline-svg id="copy_url_button" src="/images/share-white-48dp.svg" title="copy memo URL"></img-inline-svg>
        <img-inline-svg id="history_button" src="/images/ic_history_48px.svg" title="show history"></img-inline-svg>
        <span id="memo_id" title="memo id"></span>
      </nav>
      <!-- Above the memo rather than below it: what a save did is read before the text is, not
           after scrolling to the end of it. -->
      <footer id="status"></footer>
      <!-- <img id="expand_img" src="/images/ic_expand_more_48px.svg"> -->
      <div id="presentation">Loading...</div>
      <div id="editing" style="display: none">
        <nav id="edit_toolbar">
          <img-inline-svg id="today_button" src="/images/ic_today_48px.svg" title="insert date"></img-inline-svg>
          <img-inline-svg id="checkbox_button" src="/images/check_box-white-48dp.svg" title="insert markdown checkbox"></img-inline-svg>
          <img-inline-svg id="link_button" src="/images/ic_link_48px.svg" title="insert markdown link"></img-inline-svg>
          <img-inline-svg id="location_button" src="/images/ic_place_48px.svg" title="insert a link to where you are"></img-inline-svg>
          <img-inline-svg id="table_button" src="/images/border_all-white-48dp.svg" title="insert markdown table"></img-inline-svg>
          <img-inline-svg id="crypto_button" src="/images/enhanced_encryption-white-48dp.svg" title="insert secret info"></img-inline-svg>
          <img-inline-svg id="upload_button" src="/images/attach_file-white-48dp.svg" title="attach a file or image"></img-inline-svg>
          <input type="file" id="file_upload" style="display: none">
          <img-inline-svg id="save_all_button" src="/images/cloud_upload-white-48dp.svg" title="save to server"></img-inline-svg>
        </nav>
        <div id="edit_meta">
          <span id="edit_user"></span>
          <time id="edit_timestamp"></time>
          <memogroup-list id="edit_memogroup" title="sharing"></memogroup-list>
          <!-- Here rather than in one of the toolbars: this row is on screen in both the reading
               view and the editor — it is moved between the two — so one control is enough, and
               the theme can be changed without leaving what is being read or written. -->
          <theme-list id="edit_theme" title="theme"></theme-list>
        </div>
        <textarea id="source" autocomplete="off" ></textarea>
      </div>
    </div>
`;

/**
 * Write text to the clipboard. The async Clipboard API is the way; the old execCommand path
 * is the fallback for a browser that refuses it (permission, an older WebView), so copying the
 * link still works without needing the reader to select the URL from the status line.
 */
async function copy_text(text: string): Promise<void> {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch (e) {
      konsole.log("Clipboard API refused the copy, trying the fallback", e);
    }
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.position = "fixed";
  area.style.top = "0";
  area.style.left = "0";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    if (!document.execCommand("copy")) {
      throw new Error("the browser refused the copy command");
    }
  } finally {
    area.remove();
  }
}

declare global {
  interface Date {
    toIsoString: () => string;
  }
}

Date.prototype.toIsoString = function () {
  let tzo = -this.getTimezoneOffset(),
    dif = tzo >= 0 ? "+" : "-",
    pad = (num) => num.toString().padStart(2, '0');
  return (
    this.getFullYear() +
    "-" +
    pad(this.getMonth() + 1) +
    "-" +
    pad(this.getDate()) +
    "T" +
    pad(this.getHours()) +
    ":" +
    pad(this.getMinutes()) +
    ":" +
    pad(this.getSeconds()) +
    dif +
    // Whole hours and the minutes left over, both unsigned: the sign is the dif above. Dividing
    // 330 by 60 gives 5.5, which used to be padded into a timezone of "+5.5:30".
    pad(Math.trunc(Math.abs(tzo) / 60)) +
    ":" +
    pad(Math.abs(tzo) % 60)
  );
};

type MyElement = HTMLElement & HTMLInputElement & PasswordThen;
export class MemoEditor extends HTMLElement {
  private $: { [key: string]: MyElement } = {};
  private _edit: Undef<boolean>;
  private _memoId: Undef<number>;
  private _memogroup: Undef<IdName>;
  private _user: Undef<IdName>;
  private _timestamp: Undef<number>;
  private _readonly: Undef<boolean>;
  private _owned: Undef<boolean>;
  private _uploading: Undef<boolean>;
  private _digest: Undef<string>;
  private _password: Undef<string>;
  /// The text that was last encrypted and what it came to, kept so that saving the same text
  /// again does not encrypt it again — see _encrypt.
  private _encrypted_from: Undef<string>;
  private _encrypted_to: Undef<string>;
  /// The text as it stood when it was last in step with the local database, and whether the
  /// cached record says that copy still holds changes the server has not seen. Between saves
  /// these two are what the save button's colour is decided from.
  private _saved_text: Undef<string>;
  private _dirty: Undef<boolean>;
  /// Bumped whenever the sharing panel is closed or a newer request takes over, so a permission
  /// reply that arrives late cannot put an old memo's sharing on the one now open.
  private _sharing_request = 0;

  constructor() {
    super();
    this.initialize();
  }

  get memoId(): Undef<number> {
    return this._memoId;
  }
  async initialize() {
    const shadow = this.attachShadow({ mode: "open" });
    shadow.innerHTML = template;

    // build a cache of elements with an id
    shadow.querySelectorAll<MyElement>("[id]").forEach((e) => {
      this.$[e.id] = e;
    });

    // There is no memo yet, so there is no history to show.
    this._show_history_button();
    this._show_memo_id();
    this._update_encryption_button();

    this.$.memo_list_button.addEventListener("click", () => {
      // Straight to the memo list/search page, whatever path of links led to this memo.
      events.navigate("/memo/");
    });

    // show the password dialog
    this.$.password_button.addEventListener("click", async () => {
      const pwd = await promptPassword(this._password);
      this._password = pwd ? pwd : this._password;
    });

    this.$.encryption_button.addEventListener("click", () => {
      void this._toggle_encryption();
    });

    // Editing
    this.$.edit_button.addEventListener("click", () => {
      if (this._readonly) {
        return;
      }
      if (this._edit) {
        this._show_presentation();
      } else {
        this._show_editor();
      }
    });

    this.$.sharing_button.addEventListener("click", () => {
      void this._show_sharing();
    });

    this.$.copy_url_button.addEventListener("click", () => {
      void this._copy_memo_url();
    });

    this.$.history_button.addEventListener("click", () => {
      if (this._memoId === undefined || this._memoId < 0 || this._owned === false) return;
      // Through the app's own navigation, so the editor writes what it holds to this device and
      // the page changes without a reload — the same road the menu's internal entries take.
      events.navigate(`/memo/${this._memoId}/history`);
    });

    this.$.crypto_button.addEventListener("click", async () => {
      if (!this._edit) return;
      await this._get_password();

      const start_offset = this.$.source.selectionStart ?? undefined;
      const end_offset = this.$.source.selectionEnd ?? undefined;
      let s = this.$.source.value;
      s = s.slice(0, end_offset) + ENCRYPTED_PART_END + s.slice(end_offset);
      s = s.slice(0, start_offset) + ENCRYPTED_PART + s.slice(start_offset);
      this.$.source.value = s;
      // Writing the value in code raises no input event, and the memo has changed just as much as
      // if it had been typed.
      this.$.source.dispatchEvent(new Event("input"));
    });

    /**
     * It will insert the text into the memo.
     * If the parameter is a function, will insert into the memo the processing
     * of the selection
     * @param process
     */
    const insertText = (process) => {
      const editor = this.$.source;
      const start_offset = editor.selectionStart;
      const end_offset = editor.selectionEnd;
      // Nothing to insert into the moment there is no selection to work with. Zero is not that
      // moment: a caret at the very start of the memo is at offset 0, and this used to be a
      // truthiness test, which refused to insert anything for any memo the reader had not
      // scrolled into.
      if (start_offset === null || end_offset === null) {
        return false;
      }
      const toInsert = (process instanceof Function) ?
        process(editor.value.substring(start_offset, end_offset))
        : process;
      if(toInsert) {
        let s = editor.value;
        editor.value = s.substring(0, start_offset) + toInsert + s.substring(end_offset);
        editor.selectionStart = start_offset;
        editor.selectionEnd = start_offset + toInsert.length;
        // Writing the value in code raises no input event, and the memo has changed just as much
        // as if it had been typed — the button should say so.
        editor.dispatchEvent(new Event("input"));
        return true;
      }
      return false;
    };

    this.$.today_button.addEventListener("click", () => {
      const today = new Date().toISOString().substring(0, 10);
      insertText(`\n_${today}_  \n`);
    });

    this.$.checkbox_button.addEventListener("click", async () => {
      insertText("- [ ] ");
    });

    this.$.link_button.addEventListener("click", async () => {
      insertText(s => {
        let text = "";
        try {
          text = new URL(s).hostname;
        } catch (error) {}
        return `[${text}](${s})`;
      });
    });

    // A link that opens where the memo is being written. The browser has to be asked, which takes
    // a moment — and may end in the reader being told why it will not say. The caret is noted
    // before the asking and put back when the answer comes: meanwhile the reader may have clicked
    // somewhere else in the memo, and the link belongs where they were when they asked for it.
    this.$.location_button.addEventListener("click", async () => {
      const editor = this.$.source;
      const start_offset = editor.selectionStart;
      const end_offset = editor.selectionEnd;
      try {
        const position = await current_position();
        if (start_offset !== null && end_offset !== null) {
          editor.selectionStart = start_offset;
          editor.selectionEnd = end_offset;
        }
        insertText(`[${position.label}](${position.url})`);
      } catch (e) {
        konsole.error("Could not find out where this is", e);
        // Whatever the browser said, in the browser's own terms: it is the reader who has to allow
        // it, or go outside to get a fix.
        this.$.status.innerText = e instanceof Error ? e.message : `${e}`;
      }
    });

    this.$.table_button.addEventListener("click", async () => {
      insertText(alignedText`
      | head1 | head2 |  | 
      |:---|---|---:|
      | cell 1 | cell2 |  |
      |  |  |  |
      `);
    });

    this.$.save_all_button.addEventListener("click", async () => {
      await this.save_local_only({ type: "Sync with server" });
      await server_comm.save_all();
    });

    // React to an edit as it is made, rather than when the memo next reaches the database.
    this.$.source.addEventListener("input", () => {
      this._show_save_colour();
      this._update_encryption_button();
    });

    // Upload a file and insert its markdown link where the cursor is. Shared by the file
    // chooser and pictures pasted into the editor.
    const upload_and_link = async (file: File): Promise<boolean> => {
      let filename: Undef<string>;
      let original_filename: Undef<string>;
      const memo_id = this._memoId !== undefined && this._memoId > 0 ? this._memoId : undefined;
      for (let i = 0; i < 3 && !filename; i++) {
        if (i) {
          konsole.log(`Attempt ${i + 1} to upload file`);
        }
        [filename, original_filename] = await server_comm.upload_file(
          file,
          this.$.edit_memogroup.value,
          memo_id
        );
      }
      if (!filename) {
        konsole.error(`will not create a link, upload did not succeed`);
        return false;
      }
      // remove leading ! if file type can not be displayed by the browser
      const fileExtensions = new Set(['.jpg', '.jpeg', '.png', '.gif', '.bmp', '.webp', '.svg']);
      const extension = filename.includes('.') ? filename.slice(filename.lastIndexOf('.')).toLowerCase() : '';
      const prefix = fileExtensions.has(extension) ? '!' : '';
      const fileLink = `\n${prefix}[${original_filename}](/files/${filename})\n`;
      return insertText(fileLink);
    };

    // pasting images attaches them; pasting a bare link turns it into markdown
    this.$.source.addEventListener("paste", (event) => {
      const clipboard = event.clipboardData;
      if (!clipboard) return;
      const images = clipboard_images(clipboard);
      if (images.length > 0) {
        event.preventDefault();
        // Uploaded one after the other so the links land in the order they were pasted.
        void (async () => {
          for (const image of images) {
            await upload_and_link(image);
          }
        })();
        return;
      }
      const text = clipboard.getData("text/plain");
      if (!text?.startsWith("http://") && !text?.startsWith("https://")) return;
      // Only take the paste over if the link can actually go in: a paste that is swallowed and
      // then not replaced would leave the reader with nothing at all.
      if (insertText(`[${new URL(text).hostname}](${text})`)) {
        event.preventDefault();
      }
    });

    this.$.source.addEventListener("click", (event) => {
      const editor = this.$.source;
      const interestPoint = editor.selectionStart;
      if(interestPoint !== null) {
        const new_text = memo_processing.toggle_checkbox(
            editor.value,
            interestPoint
        );
        if (new_text) {
          editor.value = new_text;
          editor.selectionStart = interestPoint;
          editor.selectionEnd = interestPoint;
          editor.dispatchEvent(new Event("input"));
        }
      }
    });

    this.$.upload_button.addEventListener('click', (event) => {
      if(this._uploading) {
        konsole.log('upload already in progress, debouncing');
        return;
      }
      this._uploading = true;
      this.$.file_upload.click();
      setTimeout(() => this._uploading = false, 2000);
    });

    this.$.file_upload.addEventListener('change', async () => {
      const input = this.$.file_upload;
      const file = input.files?.[0];
      if (!file) return;
      // Clearing lets the same file be chosen again after removing its link.
      input.value = "";
      await upload_and_link(file);
    });

    // listen to saving events
    raspandac.on("savingEvent", (event) => {
      konsole.log("Received saving event", event);
      this.$.status.innerText = event.detail;
      // Not this._memoId = undefined. A status line is a message to show, not a reason to forget
      // which memo is open: save_local_only returns early when there is no memo, so clearing it
      // here meant a single database error — the only thing that emits this today — stopped the
      // editor saving anything at all until the page was reloaded. show_status clears it where
      // that is the point, because there really is no memo to hold.
    });

    raspandac.on("saveAllStatus", event => {
      konsole.log(
        `Received saveAllStatus event, detail ${event.detail}`
      );
      this.$.save_all_button.style.color = (event as CustomEvent).detail;
      konsole.log(`Button color is: [${this.$.save_all_button.style.color}]`);
    });

    // What a save-all run did with the memos it could not save. Deliberately not the
    // savingEvent above: that one clears the memo this editor is holding, and a report about a
    // save is no reason to stop editing.
    raspandac.on("saveAllReport", event => {
      konsole.log(`Received saveAllReport event, detail ${event.detail}`);
      this.$.status.innerText = event.detail;
    });

    raspandac.on("themeChanged", (event: CustomEvent<string>) => {
      konsole.log(`Received themeChanged event, detail ${event.detail}`);
      this.setAttribute("data-theme", event.detail);
    });

    raspandac.on("memoChangeId", (event: CustomEvent) => {
      konsole.log(
        `Received memoChangeId event, detail ${event.detail}`
      );
      if (event.detail.old_id === this._memoId) {
        this._memoId = event.detail.new_id;
        this._show_history_button();
        this._show_memo_id();
        window.history.replaceState(null, "", `/memo/${event.detail.new_id}`);
      }
    });

    raspandac.on("memoDeleted", (event: CustomEvent) => {
      konsole.log(
        `Received memoDeleted event, detail ${event.detail}`
      );
      if (this.memoId === event.detail) {
        this.show_status(`# Memo ${this.memoId} has been deleted`);
      }
    });

    // save every time we might get rid of the page content
    const save = this.save_local_only.bind(this);
    window.addEventListener("blur", save);
    window.addEventListener("beforeunload", save);
    window.addEventListener("pagehide", save);
    window.addEventListener("pageshow", save);
    window.addEventListener("popstate", save);
    raspandac.on("navigate", save);

  } // end of initialize

  _show_presentation() {
    this._move_header_in_presentation();
    this.$.presentation.style.display = "block";
    this.$.editing.style.display = "none";
    this._edit = false;
    this.$.edit_button.style.color = "";
    this._hide_sharing();
    this._display_markdown();
  }
  _show_editor() {
    this._move_header_in_editor();
    this.$.presentation.style.display = "none";
    this.$.editing.style.display = "";
    this._edit = true;
    this.$.edit_button.style.color = ACTIVE_TOOLBAR_COLOR;
    this._hide_sharing();
  }

  _move_header_in_presentation() {
    const header = this.$.edit_meta;
    header.parentElement?.removeChild(header);
    //konsole.log(`insert memo header before presentation`);
    const target = this.$.presentation;
    target?.parentNode?.insertBefore(header, target);

  }

  _move_header_in_editor() {
    const header = this.$.edit_meta;
    header.parentElement?.removeChild(header);
    //konsole.log(`insert memo header before source`);
    const target = this.$.source;
    target?.parentNode?.insertBefore(header, target);
  }

  _resizeTextArea() {
    console.log('_resizeTextArea', this.$.source.scrollHeight, this.$.source.style.height);
    let scrollHeight = this.$.source.scrollHeight;
    if (scrollHeight > 400) scrollHeight = 400;
    this.$.source.style.height = scrollHeight + "px";
  }

  connectedCallback() {
    this._resizeTextArea();
    this._follow_theme();
  }

  /// Mirror the page's theme onto this element, which is what the `:host([data-theme="…"])` rules
  /// above read. The colours need nothing of this — they arrive through the custom properties —
  /// but the layout a theme brings has to be written here, inside the shadow root, and this is how
  /// it learns which theme is on. See theme.ts and events.ts ("themeChanged").
  _follow_theme() {
    this.setAttribute("data-theme", current_theme());
  }

  set memoId(memoId: number) {
    this._memoId = memoId;
    this._show_history_button();
    this._show_memo_id();
  }

  set memogroup(memogroup: Undef<IdName>) {
    this._memogroup = memogroup;
  }

  _display_markdown() {
    let text = this.$.source.value;
    if (!text.startsWith("#")) {
      text = "```\n" + text + "\n```";
    }
    wasm_ready().then(() => {
      this.$.presentation.innerHTML = process_markdown(text, 16, window.location.origin);
    });
  }

  set value(markdown: string) {
    this.$.source.value = markdown;
    this._display_markdown();
    this._update_encryption_button();
    if (this.isConnected) this._resizeTextArea();
  }

  /**
   * The password to encrypt or decrypt with, asking for it if it is not known yet.
   *
   * Answers nothing when the reader cancels the prompt, and that has to be told apart from a
   * password: what was stored before is kept, and the caller decides what to do without one
   * rather than being handed an undefined to pass along to the encryption.
   */
  async _get_password(): Promise<Undef<string>> {
    if (this._password) {
      return this._password;
    }
    const pwd = await promptPassword(this._password);
    if (pwd) {
      this._password = pwd;
    }
    return this._password;
  }
  __get_password() {
    if (this.$.password.value) {
      return Promise.resolve<string>(this.$.password.value);
    }
    return new Promise<string>((resolve, reject) => {
      this.$.password.then = { resolve, reject };
      this.$.modal_password.style.display = "flex";
    });
  }

  /**
   * The single lock button shows the current state of the text: a closed padlock when the
   * text contains encrypted sections, an open one when it is clear (whether or not it carries
   * 「…」 markers waiting to be encrypted).
   */
  _update_encryption_button() {
    const button = this.$.encryption_button;
    if (!button) return;
    // The segment test lives in wasm, so it can only be called once the module has loaded. The
    // template starts with the open padlock, and this fills in the real state as soon as an
    // answer is possible.
    void wasm_ready()
      .then(() => {
        const encrypted = has_encrypted_segments(this.$.source.value);
        const src = encrypted ? "/images/ic_lock_48px.svg" : "/images/ic_lock_open_48px.svg";
        if (button.getAttribute("src") !== src) button.setAttribute("src", src);
        button.setAttribute(
          "title",
          encrypted ? "memo is encrypted — click to decrypt" : "memo is not encrypted — click to encrypt"
        );
      })
      .catch((e: unknown) => konsole.error("Could not read the memo encryption state", e));
  }

  /**
   * One button for both directions. Encrypted text is decrypted; clear text carrying the
   * 「…」 secret markers is encrypted; clear text with nothing marked has nothing to encrypt.
   * Every outcome is said in the status line, and a failed decryption leaves the text and the
   * closed padlock exactly as they were.
   */
  async _toggle_encryption() {
    await wasm_ready();
    const stored = this.$.source.value;
    if (has_encrypted_segments(stored)) {
      const password = await this._get_password();
      if (!password) {
        this.$.status.innerText = "No password was given, so the memo was not decrypted.";
        this._update_encryption_button();
        return;
      }
      let clear_text = stored;
      let failure: Undef<string>;
      try {
        clear_text = memo_decrypt(stored, password);
      } catch (e) {
        failure = e instanceof Error ? e.message : `${e}`;
      }
      // A wrong password does not decode to readable text: the wasm decryptor hands back the
      // stored ciphertext unchanged. A successful decryption replaces each encrypted section
      // with 「clear text」. Both are checked so a failure cannot be saved over the ciphertext.
      const failed =
        failure !== undefined ||
        clear_text === stored ||
        !clear_text.includes(ENCRYPTED_PART);
      if (failed) {
        konsole.error(
          `Could not decrypt memo ${this._memoId}`,
          failure ?? "wrong password or unreadable ciphertext"
        );
        // The cached password was wrong; the next press asks again instead of retrying it.
        this._password = undefined;
        this.$.status.innerText =
          failure !== undefined
            ? `Decryption failed: ${failure}. The memo is still encrypted.`
            : "Decryption failed: bad password. The memo is still encrypted.";
        this._update_encryption_button();
        return;
      }
      // The pair is recorded because decrypting is not an edit: what was decrypted is the memo
      // the server holds, and saving it again has to produce exactly that ciphertext. Encrypting
      // afresh writes a new nonce, which makes a memo nobody touched look changed — marked dirty
      // for ever, and sent back to the server on every save.
      this._encrypted_from = clear_text;
      this._encrypted_to = stored;
      this.value = clear_text;
      this.$.status.innerText = "Memo decrypted.";
      return;
    }

    if (!stored.includes(ENCRYPTED_PART)) {
      this.$.status.innerText =
        "Nothing to encrypt: select text and use the secret button to mark it with 「…」 first.";
      this._update_encryption_button();
      return;
    }

    const password = await this._get_password();
    if (!password) {
      this.$.status.innerText = "No password was given, so the memo was not encrypted.";
      this._update_encryption_button();
      return;
    }
    try {
      const encrypted = await this._encrypt();
      if (encrypted === stored) {
        this.$.status.innerText = "Nothing was encrypted.";
        this._update_encryption_button();
        return;
      }
      this.value = encrypted;
      this.$.status.innerText = "Memo encrypted.";
      await this.save_local_only({ type: "Encryption button" });
    } catch (e) {
      const message = e instanceof Error ? e.message : `${e}`;
      this.$.status.innerText = `Encryption failed: ${message}`;
      this._update_encryption_button();
    }
  }

  async _encrypt() {
    const src = this.$.source.value;
    if (src.indexOf(ENCRYPTED_PART) === -1) {
      return src;
    }
    // Encrypting is not repeatable — each call writes a new nonce — so the same text encrypted
    // twice gives different bytes. Doing that on every save would make a memo nobody had touched
    // look changed for ever: dirty in the list, uploaded again on every save. The last result is
    // kept for as long as the text it was made from is what the editor still holds.
    const encrypted_already = this._encrypted_to;
    if (this._encrypted_from === src && encrypted_already !== undefined) {
      return encrypted_already;
    }
    const password = await this._get_password();
    if (!password) {
      // The text asks to be encrypted and there is nothing to encrypt it with. Handing the text
      // back as it stands would write the secret out in the clear, so the save is refused;
      // save_local_only reports that and leaves the memo where it is, in the editor.
      throw new Error(`${ENCRYPTED_PART}…${ENCRYPTED_PART_END} needs a password, and none was given`);
    }
    const encrypted = memo_encrypt(src, password, +new Date());
    this._encrypted_from = src;
    this._encrypted_to = encrypted;
    return encrypted;
  }

  async save_local_only(event: HasType) {
    const cause = (event && event.type) || "no event supplied";
    if (!this._memoId) {
      konsole.log("save_local_only, triggered by", cause, "; no memo in the editor, nothing to save");
      return;
    }
    let current_memo: Undef<Memo>;
    try {
      current_memo = await this.get_memo();
    } catch (e) {
      // get_memo refuses when the text asks to be encrypted and there is no password to do it
      // with. Nothing is written, the text stays in the editor where the reader can copy it out,
      // and the button says it has not reached anywhere.
      konsole.error(`save_local_only ${this._memoId} could not prepare the memo for saving`, e);
      this.$.status.innerText = `${e instanceof Error ? e.message : e} — the memo was not saved.`;
      events.save_all_status(events.SaveAllStatus.Edited);
      return;
    }
    if(current_memo === undefined) {
      konsole.log("Current memo is undefined, probably has no id, not saving");
      return
    }
    const digest = await digestMessage(current_memo.text);
    if(this._digest === digest && this._memogroup === current_memo.memogroup) {
      konsole.log("save_local_only, triggered by", cause, "; digest and memogroup are identical, no need to save");
      // Nothing was written, so nothing about the record has changed — but the reader may have
      // typed and undone since the button was last coloured, so let it catch up.
      this._saved_text = this.$.source.value;
      this._show_save_colour();
      return;
    }
    konsole.log(`save_local_only ${this._memoId}, triggered by: ${cause}`);
    let saved_memo: Memo;
    try {
      saved_memo = await db.save_local_only(current_memo);
      // Say so, because the record has changed and anything drawn from it is now out of date.
      // The list of titles is the one that matters: it draws its markers from the cache, and
      // without this a memo edited and left behind went on looking untouched until the list
      // happened to be drawn again.
      events.memo_saved_locally(this._memoId);
    } catch (e) {
      // Writing to this device's database failed, which is the one thing the red button means:
      // the memo is not on the server and it is not here either, so there is nothing left to
      // retry from. Failing to *sync* is the other thing — the memos are safe locally and the
      // button stays orange, where "not on the server yet" already lives.
      konsole.error(
        `save_local_only ${this._memoId} could not be written to the local database`,
        e
      );
      events.save_all_status(events.SaveAllStatus.Failed);
      // The red button alone says something is wrong; this says what, and what to do about it.
      // The text on screen is all that is left of the memo — the database did not take it — so
      // copying it out is the one thing that helps.
      this.$.status.innerText =
        `Could not save memo ${this._memoId} to this device's database, and it is not on the ` +
        `server either. Copy the text somewhere safe before closing the page.`;
      return;
    }
    if (saved_memo.timestamp && this._timestamp && (saved_memo.timestamp > this._timestamp)) {
      konsole.log(
        `save_local_only ${this._memoId}, save happened, current timestamp: ${this._timestamp ? new Date(this._timestamp).toIsoString(): "none"}, cache timestamp ${new Date(saved_memo.timestamp).toIsoString()}`
      );
      this._timestamp = saved_memo.timestamp;
      this._display_timestamp();
      this._digest = digest;
    } else {
      konsole.log(
        `Save local of memo ${this._memoId} did not happen, we didn't get a new timestamp, old ${this._timestamp}, new ${saved_memo.timestamp}`
      );
    }
    // What the editor holds is what the button is coloured from, and it is the text the reader
    // typed: the encrypted form the database was given is not what is on screen, so comparing the
    // two left every memo with an encrypted part claiming an edit that was not there.
    this._saved_text = this.$.source.value;
    this._dirty = saved_memo.dirty;
    this._show_save_colour();
  }

  new_memo() {
    this._memoId = -+new Date();
    this._show_memo_id();
    konsole.log("New memo in editor", this._memoId);
    window.history.replaceState(null, "", `/memo/${this._memoId}`);
    this.memogroup = undefined;
    this._user = undefined;
    this.$.edit_user.innerText = "";
    this._timestamp = 0;
    this._display_timestamp();
    this.$.source.value = "";
    this._update_encryption_button();
    this.$.edit_memogroup.value = "-1";
    this._readonly = false;
    // Whoever writes a new memo owns it, so the group is theirs to choose from the start.
    this._show_memogroup_editable(true);
    this._digest = undefined;
    // Empty, unsaved and unchanged: neutral, like any other memo just opened. Nothing is stored
    // yet, so the empty text is what the editor has written.
    this._saved_text = "";
    this._dirty = false;
    this._show_save_colour();
    this._show_editor();
  }

  /**
   * Extracts a full memo structure. It is always encrypted
   */
  async get_memo(): Promise<Undef<Memo>> {
    // Every memo should have an id
    // TODO investigate the case where it does not have one
    if(this._memoId === undefined) {
      return;
    }
    const encrypted_source = await this._encrypt();
    return {
      id: this._memoId,
      memogroup: (this.$.edit_memogroup as unknown as GroupList).memogroup,
      // In the form the server stores, so that what is written here and what comes back from a
      // fetch are the same text — see canonical_memo_text.
      text: memo_processing.canonical_memo_text(encrypted_source),
      user: this._user,
      timestamp: this._timestamp,
      readonly: this._readonly,
    };
  }

  async set_memo(memo: Memo, from_local: boolean) {
    konsole.log("Activating memo in editor", memo.id);

    // A status line belongs to the memo that was open when it was written.
    this.$.status.innerText = "";
    await this.save_local_only({ type: "set_memo" });

    this._memoId = memo.id;
    this._show_memo_id();
    this._memogroup = memo.memogroup;
    this._user = memo.user;
    this.value = memo.text;
    // maybe just keeping a full copy of the text is better
    this._digest = await digestMessage(memo.text);
    this.$.edit_user.innerText = memo?.user?.name ?? "";
    await (this.$.edit_memogroup as unknown as MemoGroupList).build_options(!from_local);
    if (memo.memogroup) {
      // Not `value = ...`: a memo shared with the reader is in the group of whoever shared it,
      // which is not among their own groups and has no option in this control to hold it.
      (this.$.edit_memogroup as unknown as MemoGroupList).show_group(memo.memogroup);
    } else {
      this.$.edit_memogroup.value = "-1";
    }
    this._timestamp = memo.timestamp;
    this._readonly = !!memo.readonly;
    this._show_memogroup_editable(memo.owned);
    this._display_timestamp();

    // Whatever the memo before this one did is not news about this one. The text now in the
    // editor is what was last written, and the cached record says whether that copy still holds
    // changes the server has not seen — from those two the button gets its colour.
    this._saved_text = memo.text;
    this._dirty = memo.dirty;
    this._show_save_colour();

    this._show_presentation();
  }

  /**
   * Put a merged text into the memo that is open without changing how it is being shown.
   *
   * save_all merges a newer server copy into the local one. Replacing the memo through set_memo
   * would switch to the presentation while the reader may still be editing, so only the text and
   * what the editor knows about it are updated here: the editing/presentation view, group,
   * ownership and sharing state stay as they are.
   */
  async apply_merged_memo(memo: Memo) {
    konsole.log("Applying merged text in editor for memo", memo.id);
    this.value = memo.text;
    this._digest = await digestMessage(memo.text);
    this._saved_text = memo.text;
    this._dirty = memo.dirty;
    this._show_save_colour();
  }

  /**
   * Display some status text like loading... etc
   * @param text
   */
  show_status(text: string) {
    konsole.log("Display status in editor", text);
    this.$.status.innerText = "";
    this._memoId = undefined;
    this._show_memo_id();
    this._memogroup = undefined;
    this._user = undefined;
    this.value = text;
    this.$.edit_user.innerText = "";
    this.$.edit_memogroup.value = "-1";
    this._timestamp = undefined;
    this._readonly = true;
    // There is no memo here, so there is nothing to change the group of.
    this._show_memogroup_editable(undefined);
    // Neither is there anything to save, and no memo for a text to be in step with.
    this._saved_text = undefined;
    this._dirty = undefined;
    events.save_all_status(events.SaveAllStatus.Neutral);
    this._display_timestamp();
    this._show_presentation();
  }

  _display_timestamp() {
    // Nothing of its own to show — a memo that has never been saved, or a page showing something
    // that is not a memo at all. The header is cleared rather than left with the last memo's time
    // over it.
    this.$.edit_timestamp.innerText = this._timestamp
      ? new Date(this._timestamp).toIsoString()
      : "";
  }

  /**
   * Colour the save button for what is in the editor at this moment.
   *
   * The button follows the editing, not only the database, and it says which of the two places
   * the memo has reached. Text that has moved on from what was last written is in this browser
   * and nowhere else, which is its own colour; once written it is in the local database and
   * waiting for the server, which is the other one. Putting the text back the way it was puts
   * the colour back with it, rather than leaving it claiming a change that is no longer there.
   */
  _show_save_colour() {
    const edited = this.$.source.value !== this._saved_text;
    if (edited) {
      events.save_all_status(events.SaveAllStatus.Edited);
    } else if (this._dirty) {
      events.save_all_status(events.SaveAllStatus.Dirty);
    } else {
      events.save_all_status(events.SaveAllStatus.Neutral);
    }
  }

  /**
   * Whether the reader may put this memo in another group: only its owner may, and the server
   * refuses it for anybody else (2F002). This only takes the control away — enforcement is the
   * trigger on memo, not a disabled dropdown.
   *
   * A memo that has not said whose it is keeps the control enabled. Unknown ownership is not a
   * reason to take an action away from the owner, and a memo that is only cached, or being
   * edited offline, may not have been asked yet. If it turns out to be somebody else's, the save
   * is refused and the reader is told.
   */
  _show_memogroup_editable(owned: Undef<boolean>) {
    this._owned = owned;
    const list = this.$.edit_memogroup as unknown as MemoGroupList;
    if (list) {
      list.readonly = owned === false;
    }
    // Ownership is also what decides whether there is a history to show.
    this._show_history_button();
  }

  /**
   * Show the history button only when there is a history to open: a memo that is on the server
   * and is the reader's own. An unsaved memo has no versions yet, and a memo shared with the
   * reader is theirs to read but not to see the history of — the endpoint answers 404 for it.
   */
  _show_history_button() {
    const button = this.$.history_button;
    if (!button) return;
    const available =
      this._memoId !== undefined && this._memoId > 0 && this._owned !== false;
    // Not `hidden`: the element's own shadow styles set a display on the host, which would win
    // over the user-agent's rule for the attribute.
    button.style.display = available ? "" : "none";
  }

  /**
   * The id beside the toolbar icons: the number in the page's /memo/<id> URL, dimmed. A new
   * memo has only a negative placeholder until its first save, so it shows nothing until then.
   */
  _show_memo_id() {
    const element = this.$.memo_id;
    if (!element) return;
    element.innerText =
      this._memoId !== undefined && this._memoId > 0 ? String(this._memoId) : "";
  }

  /**
   * Put a markdown link to the memo on the clipboard. Only a memo the server has assigned an id
   * has an address somebody else can open; a new memo is still only here (and its negative
   * placeholder id would lead nowhere).
   */
  async _copy_memo_url() {
    const id = this._memoId;
    if (id === undefined || id < 0) {
      this.$.status.innerText = "Save the memo to the server before copying its link.";
      return;
    }
    const url = new URL(`/memo/${id}`, window.location.origin).href;
    const first_line = this.$.source.value.split(/\r?\n|\r/)[0] ?? "";
    const title = first_line.replace(/^#+\s+/, "").replace(/([\\[\]])/g, "\\$1");
    const link = `[memo: ${title}](${url})`;
    try {
      await copy_text(link);
      this.$.status.innerText = `Memo link copied: ${link}`;
    } catch (e) {
      konsole.error("Could not copy the memo link", e);
      this.$.status.innerText = `Could not copy the memo link automatically: ${link}`;
    }
  }

  /// Close the sharing panel and return the button to its ordinary colour. Also drops any
  /// permission fetch still in flight, which would otherwise open the panel after the memo has
  /// changed or the reader has left editing.
  _hide_sharing() {
    this._sharing_request++;
    this.$.sharing_button.style.color = "";
    this.$.presentation.querySelector("#explicit_permissions")?.remove();
    this.$.presentation.querySelector(`#${MEMO_GRAPH_ID}`)?.remove();
    if (this.$.status.innerText === "This memo is not shared.") {
      this.$.status.innerText = "";
    }
  }

  /// Build and insert the memo link graph above the memo. Memos the server has but this device
  /// does not are fetched first, then the wasm module keeps only the component containing the
  /// current memo and draws it. The open editor's text replaces its cached copy so links not yet
  /// saved are included too.
  async _draw_memo_graph(request: number) {
    try {
      await server_comm.cache_missing_memos();
    } catch (e) {
      if (request !== this._sharing_request) return;
      konsole.error("Could not fetch the memos missing from the cache for the link graph", e);
    }
    if (request !== this._sharing_request) return;

    let entries: Array<{ id: number; text: string }> = [];
    try {
      entries = (await db.cached_memos()).map((cache_memo) => ({
        id: cache_memo.id,
        text: cache_memo.local?.text ?? "",
      }));
    } catch (e) {
      konsole.error("Could not read the memo cache for the link graph", e);
    }
    if (this._memoId !== undefined) {
      const current = { id: this._memoId, text: this.$.source.value };
      const existing = entries.findIndex((entry) => entry.id === current.id);
      if (existing >= 0) entries[existing] = current;
      else entries.push(current);
    }

    let svg: string;
    try {
      await wasm_ready();
      svg = memo_graph_svg(
        JSON.stringify(entries),
        window.location.origin,
        this._memoId ?? null
      );
    } catch (e) {
      konsole.error("Could not generate the memo link graph", e);
      return;
    }
    if (request !== this._sharing_request) return;

    const container = document.createElement("div");
    container.id = MEMO_GRAPH_ID;
    container.innerHTML = svg;
    container.addEventListener("click", (event) => {
      this._open_memo_from_graph(event.target);
    });
    container.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      if (this._open_memo_from_graph(event.target)) event.preventDefault();
    });
    this.$.presentation.insertBefore(container, this.$.presentation.firstChild);
  }

  /// Navigate to the memo whose node was clicked in the graph.
  private _open_memo_from_graph(target: EventTarget | null): boolean {
    const element =
      target instanceof Element
        ? target.closest("[data-memo-id], g[id^='memo-']")
        : null;
    if (!element) return false;
    let id_text = element.getAttribute("data-memo-id");
    if (!id_text && element.tagName.toLowerCase() === "g") {
      const id = element.getAttribute("id") ?? "";
      if (id.startsWith("memo-")) id_text = id.slice("memo-".length);
    }
    const memo_id = Number(id_text);
    if (!Number.isInteger(memo_id) || memo_id === this._memoId) return false;
    events.navigate(`/memo/${memo_id}`);
    return true;
  }

  async _show_sharing() {
    // Opening this panel replaces whatever the last action said in the status line.
    this.$.status.innerText = "";
    const DIVID = "explicit_permissions";
    const perm_div = this.$.presentation.querySelector(`#${DIVID}`);
    if (perm_div || this.$.presentation.querySelector(`#${MEMO_GRAPH_ID}`)) {
      konsole.log(`Hide explicit permissions for memo ${this._memoId}`);
      this._hide_sharing();
      return;
    }

    // Claim the request before awaiting anything: another click, or another memo, can start a
    // newer one and the late answers must not be drawn over it.
    const request = ++this._sharing_request;
    // Show progress at once — the graph and the sharing details are both still on their way —
    // and switch to the active colour only when everything for this press has arrived.
    this.$.sharing_button.style.color = PENDING_TOOLBAR_COLOR;
    const graph_done = this._draw_memo_graph(request);
    const details_done = this._show_sharing_details(request);
    void Promise.allSettled([graph_done, details_done]).then(() => {
      if (request !== this._sharing_request) return;
      this.$.sharing_button.style.color = ACTIVE_TOOLBAR_COLOR;
    });
  }

  /// The sharing permission list, or the line that says there is nothing shared to show. Runs
  /// beside the graph so neither waits for the other; the button stays orange until both finish.
  private async _show_sharing_details(request: number): Promise<void> {
    const DIVID = "explicit_permissions";
    const memogroup_id = (this.$.edit_memogroup as unknown as GroupList)?.memogroup?.id;
    if (!memogroup_id) {
      // The graph may still be shown, and the button stays on until the panel is closed.
      this.$.status.innerText = "This memo is not shared.";
      return;
    }

    const permission_lines = await server_comm.get_explicit_permission(memogroup_id);
    if (request !== this._sharing_request) return;
    if (!permission_lines?.length) {
      this.$.status.innerText = "This memo is not shared.";
      return;
    }

    const div = document.createElement("div");
    div.id = DIVID;
    this.$.presentation.insertBefore(div, this.$.presentation.firstChild);
    const title = document.createElement("h3");
    title.innerText = permission_lines[0].memo_group_name;
    div.appendChild(title);
    const dl = div.appendChild(document.createElement("dl"));
    let ug = "";
    const PERM = [' ', 'R', 'W'];
    permission_lines.forEach(p => {
      if(p.user_group_name != ug) {
        ug = p.user_group_name;
        dl.appendChild(document.createElement("dt")).innerText = `${p.user_group_name}: ${PERM[p.access]}`;
      }
      dl.appendChild(document.createElement('dd')).innerText = p.username;
    });
  }
}

konsole.log("Registering memo-editor web component");
customElements.define("memo-editor", MemoEditor);
