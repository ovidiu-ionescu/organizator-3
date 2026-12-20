/**
 * @prettier
 *
 * Inlines an SVG image so that it can be manipulated by CSS
 */
import konsole from "./console_log.js";

export class ImgInlineSvg extends HTMLElement {
  private loaded_src: string | undefined;
  private load_generation = 0;

  _color() {
    const fillColor = getComputedStyle(this).color || "white";
    // No shadow root yet means no svg to colour — which is the case for an element whose src was
    // set after it was built, and is not worth throwing over.
    const svg = this.shadowRoot?.querySelector("svg");
    if (svg) {
      svg.style.fill = fillColor;
    }
  }

  constructor() {
    super();
    const imgSrc = this.getAttribute("src");
    if(!imgSrc) {
      konsole.error("ImgInlineSvg needs a src");
      return
    }
    this.attachShadow({ mode: "open" });
    this.loaded_src = imgSrc;
    this._load(imgSrc);
  }

  private _load(src: string) {
    const shadow = this.shadowRoot;
    if (!shadow) return;
    const generation = ++this.load_generation;
    fetch(src)
      .then((response) => response.text())
      .then((svgText) => {
        // A later src change may have overtaken this fetch; the older answer must not replace
        // the icon the element is now showing.
        if (generation !== this.load_generation) return;
        shadow.innerHTML = `
        <style>
        :host {
            display: inline-block;
        }
        svg {
            width: 100%;
            height: 100%;
        }
        </style>        
        ${svgText}
        `;
        this._color();
      });
  }

  connectedCallback() {
    this._color();
  }

  static get observedAttributes() {
    return ["src", "style"];
  }

  attributeChangedCallback(name: string, oldValue: string, newValue: string) {
    if (name === "style") {
      this._color();
      return;
    }
    if (name === "src") {
      if (!newValue || newValue === this.loaded_src) return;
      this.loaded_src = newValue;
      if (!this.shadowRoot) this.attachShadow({ mode: "open" });
      this._load(newValue);
    }
  }
}
customElements.define("img-inline-svg", ImgInlineSvg);
