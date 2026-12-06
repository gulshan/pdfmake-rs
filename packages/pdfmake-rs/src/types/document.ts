/**
 * Document definition types, compatible with pdfmake 0.3.
 *
 * Stricter than `@types/pdfmake`, like the engine: what the engine rejects as an invalid
 * document is a type error (checked in `test/types/strict.ts`).
 */

// ---------------------------------------------------------------- basic values

/** CSS color names (lowercase, as pdfkit reads them). */
export type NamedColor =
  | "aliceblue"
  | "antiquewhite"
  | "aqua"
  | "aquamarine"
  | "azure"
  | "beige"
  | "bisque"
  | "black"
  | "blanchedalmond"
  | "blue"
  | "blueviolet"
  | "brown"
  | "burlywood"
  | "cadetblue"
  | "chartreuse"
  | "chocolate"
  | "coral"
  | "cornflowerblue"
  | "cornsilk"
  | "crimson"
  | "cyan"
  | "darkblue"
  | "darkcyan"
  | "darkgoldenrod"
  | "darkgray"
  | "darkgreen"
  | "darkgrey"
  | "darkkhaki"
  | "darkmagenta"
  | "darkolivegreen"
  | "darkorange"
  | "darkorchid"
  | "darkred"
  | "darksalmon"
  | "darkseagreen"
  | "darkslateblue"
  | "darkslategray"
  | "darkslategrey"
  | "darkturquoise"
  | "darkviolet"
  | "deeppink"
  | "deepskyblue"
  | "dimgray"
  | "dimgrey"
  | "dodgerblue"
  | "firebrick"
  | "floralwhite"
  | "forestgreen"
  | "fuchsia"
  | "gainsboro"
  | "ghostwhite"
  | "gold"
  | "goldenrod"
  | "gray"
  | "green"
  | "greenyellow"
  | "grey"
  | "honeydew"
  | "hotpink"
  | "indianred"
  | "indigo"
  | "ivory"
  | "khaki"
  | "lavender"
  | "lavenderblush"
  | "lawngreen"
  | "lemonchiffon"
  | "lightblue"
  | "lightcoral"
  | "lightcyan"
  | "lightgoldenrodyellow"
  | "lightgray"
  | "lightgreen"
  | "lightgrey"
  | "lightpink"
  | "lightsalmon"
  | "lightseagreen"
  | "lightskyblue"
  | "lightslategray"
  | "lightslategrey"
  | "lightsteelblue"
  | "lightyellow"
  | "lime"
  | "limegreen"
  | "linen"
  | "magenta"
  | "maroon"
  | "mediumaquamarine"
  | "mediumblue"
  | "mediumorchid"
  | "mediumpurple"
  | "mediumseagreen"
  | "mediumslateblue"
  | "mediumspringgreen"
  | "mediumturquoise"
  | "mediumvioletred"
  | "midnightblue"
  | "mintcream"
  | "mistyrose"
  | "moccasin"
  | "navajowhite"
  | "navy"
  | "oldlace"
  | "olive"
  | "olivedrab"
  | "orange"
  | "orangered"
  | "orchid"
  | "palegoldenrod"
  | "palegreen"
  | "paleturquoise"
  | "palevioletred"
  | "papayawhip"
  | "peachpuff"
  | "peru"
  | "pink"
  | "plum"
  | "powderblue"
  | "purple"
  | "red"
  | "rosybrown"
  | "royalblue"
  | "saddlebrown"
  | "salmon"
  | "sandybrown"
  | "seagreen"
  | "seashell"
  | "sienna"
  | "silver"
  | "skyblue"
  | "slateblue"
  | "slategray"
  | "slategrey"
  | "snow"
  | "springgreen"
  | "steelblue"
  | "tan"
  | "teal"
  | "thistle"
  | "tomato"
  | "turquoise"
  | "violet"
  | "wheat"
  | "white"
  | "whitesmoke"
  | "yellow"
  | "yellowgreen";

/** A color: a CSS name (`"red"`) or `#rgb` / `#rrggbb`. */
export type Color = NamedColor | `#${string}`;

/** Pattern fill: `[patternName, color]`, see `TDocumentDefinitions.patterns`. */
export type PatternFill = [string, Color];

/** Page size names from pdfkit / pdfmake. */
export type PredefinedPageSize =
  | "4A0"
  | "2A0"
  | "A0"
  | "A1"
  | "A2"
  | "A3"
  | "A4"
  | "A5"
  | "A6"
  | "A7"
  | "A8"
  | "A9"
  | "A10"
  | "B0"
  | "B1"
  | "B2"
  | "B3"
  | "B4"
  | "B5"
  | "B6"
  | "B7"
  | "B8"
  | "B9"
  | "B10"
  | "C0"
  | "C1"
  | "C2"
  | "C3"
  | "C4"
  | "C5"
  | "C6"
  | "C7"
  | "C8"
  | "C9"
  | "C10"
  | "RA0"
  | "RA1"
  | "RA2"
  | "RA3"
  | "RA4"
  | "SRA0"
  | "SRA1"
  | "SRA2"
  | "SRA3"
  | "SRA4"
  | "EXECUTIVE"
  | "FOLIO"
  | "LEGAL"
  | "LETTER"
  | "TABLOID";

/** Page size in points. `height: "auto"` grows the page with its content. */
export interface CustomPageSize {
  width: number;
  height: number | "auto";
}

export type PageSize = PredefinedPageSize | CustomPageSize;
export type PageOrientation = "portrait" | "landscape";
export type PageBreak = "before" | "beforeEven" | "beforeOdd" | "after" | "afterEven" | "afterOdd";

/** `number` (all sides), `[horizontal, vertical]` or `[left, top, right, bottom]`, in points. */
export type Margins = number | [number, number] | [number, number, number, number];

/** Width or height: points, `"auto"`, `"*"` (share of remaining space) or a percentage like `"50%"`. */
export type Size = number | "auto" | "*" | `${number}%`;

export type Alignment = "left" | "right" | "center" | "justify";
export type Decoration = "underline" | "lineThrough" | "overline";
export type DecorationStyle = "solid" | "dashed" | "dotted" | "double" | "wavy";

export interface Position {
  x?: number;
  y?: number;
}

// ---------------------------------------------------------------- styles

/** Style properties; usable inline on content nodes, in `styles` and in `defaultStyle`. */
export interface Style {
  /**
   * Link targets. Text inherits them from enclosing nodes and styles (pdfmake reads them from
   * the style stack); images and SVGs use only their own.
   */
  link?: string;
  /** 1-based page number. */
  linkToPage?: number;
  /** Name of a text node's `id`; its first line is the destination. */
  linkToDestination?: string;
  font?: string;
  fontSize?: number;
  /** OpenType feature tags such as `"liga"` or `"smcp"`. */
  fontFeatures?: string[];
  lineHeight?: number;
  bold?: boolean;
  italics?: boolean;
  alignment?: Alignment;
  color?: Color;
  background?: Color | PatternFill;
  markerColor?: Color;
  decoration?: Decoration | Decoration[];
  decorationStyle?: DecorationStyle;
  decorationColor?: Color;
  decorationThickness?: number;
  margin?: Margins;
  marginTop?: number;
  marginRight?: number;
  marginBottom?: number;
  marginLeft?: number;
  preserveLeadingSpaces?: boolean;
  preserveTrailingSpaces?: boolean;
  opacity?: number;
  characterSpacing?: number;
  leadingIndent?: number;
  sup?: boolean;
  sub?: boolean;
  fillColor?: Color | PatternFill;
  fillOpacity?: number;
  noWrap?: boolean;
  wordBreak?: "normal" | "break-all";
  columnGap?: number;
}

/** Entry of the `styles` dictionary; may extend other named styles. */
export interface NamedStyle extends Style {
  extends?: string | string[];
}

export type StyleDictionary = Record<string, NamedStyle>;

/** A style name, an inline style, or a list of both (later entries win). */
export type StyleReference = string | Style | Array<string | Style>;

// ---------------------------------------------------------------- content

/**
 * Any content: a string or number (a paragraph), an array (a stack), or a content node.
 */
export type Content = string | number | Content[] | ContentNode;

/** The content properties: a node has exactly one. */
type ContentKey =
  | "text"
  | "stack"
  | "columns"
  | "ul"
  | "ol"
  | "table"
  | "image"
  | "svg"
  | "canvas"
  | "qr"
  | "toc"
  | "pageReference"
  | "textReference"
  | "attachment"
  | "section";

/**
 * `T` with the content properties of the other kinds of node ruled out: `{ text, stack }`,
 * which the engine rejects, is a type error, and so are properties of other kinds of node.
 */
type Only<T, K extends ContentKey> = T & { [P in Exclude<ContentKey, K>]?: never };

export type ContentNode =
  | Only<ContentText, "text">
  | Only<ContentColumns, "columns">
  | Only<ContentStack, "stack">
  | Only<ContentUnorderedList, "ul">
  | Only<ContentOrderedList, "ol">
  | Only<ContentTable, "table">
  | Only<ContentImage, "image">
  | Only<ContentSvg, "svg">
  | Only<ContentCanvas, "canvas">
  | Only<ContentQr, "qr">
  | Only<ContentToc, "toc">
  | Only<ContentPageReference, "pageReference">
  | Only<ContentTextReference, "textReference">
  | Only<ContentAttachment, "attachment">
  | Only<ContentSection, "section">;

/** Properties shared by all content nodes. */
export interface ContentBase extends Style {
  style?: StyleReference;
  /** On text: the first line becomes a named destination for `linkToDestination`. */
  id?: string;
  pageBreak?: PageBreak;
  pageOrientation?: PageOrientation;
  /** Passed to `pageBreakBefore` as `node.headlineLevel`. */
  headlineLevel?: number;
  /** Keep the node on one page when it fits. */
  unbreakable?: boolean;
  /** Places the node at page coordinates (a missing `x` or `y` is 0), outside the flow: it
   * takes no space, and its margins are ignored. */
  absolutePosition?: Position;
  /** Moves the node by this offset from where it would be, outside the flow: it takes no space,
   * and its margins are ignored. */
  relativePosition?: Position;
}

/** Link targets for text, images and SVGs. */
export interface ContentLink {
  link?: string;
  linkToPage?: number;
  linkToDestination?: string;
}

export interface ContentText extends ContentBase, ContentLink {
  text: Content;
  /** Table-of-contents entry: `true`, a TOC id, or a list of them. */
  tocItem?: boolean | string | Array<string | boolean>;
  tocStyle?: StyleReference;
  tocNumberStyle?: StyleReference;
  tocMargin?: Margins;
  /** Adds the node's first line to the PDF outline (bookmarks). */
  outline?: boolean;
  /** Title of the outline entry (default: the node's text). */
  outlineText?: string;
  /** Shows the entry's children when the document opens. */
  outlineExpanded?: boolean;
  /** `id` of the outline entry to nest this one in (an entry laid out before it). */
  outlineParentId?: string;
}

export interface ContentStack extends ContentBase {
  stack: Content[];
}

/** Column width is set on the column itself: `{ width: "*", text: "..." }`. */
export type Column = Content & { width?: Size };

export interface ContentColumns extends ContentBase {
  columns: Column[];
  /**
   * The first column's content flows into the next columns, then onto the next page
   * (newspaper style); the other columns only give their widths.
   */
  snakingColumns?: boolean;
}

export type UnorderedListType = "disc" | "square" | "circle" | "none";
export type OrderedListType = "decimal" | "lower-alpha" | "upper-alpha" | "lower-roman" | "upper-roman" | "none";

export type UnorderedListElement = Content & { listType?: UnorderedListType; markerColor?: Color };
export type OrderedListElement = Content & { listType?: OrderedListType; markerColor?: Color; counter?: number };

export interface ContentUnorderedList extends ContentBase {
  ul: UnorderedListElement[];
  type?: UnorderedListType;
}

export interface ContentOrderedList extends ContentBase {
  ol: OrderedListElement[];
  type?: OrderedListType;
  /** Marker suffix (`"."`) or `[prefix, suffix]`. */
  separator?: string | [string, string];
  reversed?: boolean;
  start?: number;
}

// ---------------------------------------------------------------- tables

export interface TableCellProperties {
  rowSpan?: number;
  colSpan?: number;
  /** `[left, top, right, bottom]`. */
  border?: [boolean, boolean, boolean, boolean];
  borderColor?: [Color, Color, Color, Color];
  /** A pattern fill painted over the cell and its content. */
  overlayPattern?: PatternFill;
  overlayOpacity?: number | null;
  verticalAlignment?: "top" | "middle" | "bottom";
}

/** A table cell; `{}` fills a position covered by a row or column span. */
export type TableCell = Content | (ContentNode & TableCellProperties) | Record<string, never>;

export interface Table {
  body: TableCell[][];
  widths?: "*" | "auto" | Size[];
  heights?: number | "auto" | Array<number | "auto"> | ((row: number) => number | "auto");
  headerRows?: number;
  dontBreakRows?: boolean;
  keepWithHeaderRows?: number;
  /**
   * pdfmake-rs extension: the alignment of each column's cells (header rows included). A
   * cell's own `alignment` or style wins; `null` or a missing entry keeps the inherited
   * alignment. pdfmake ignores this property.
   */
  columnAlignments?: Array<Alignment | null>;
}

export interface Dash {
  length: number;
  space?: number;
}

export interface LineStyle {
  dash?: Dash;
}

/**
 * A callback whose parameters are checked bivariantly, so layouts written against
 * `@types/pdfmake`'s node types are accepted.
 */
type Callback<Args extends unknown[], R> = { bivarianceHack(...args: Args): R }["bivarianceHack"];

type RowCallback<T> = Callback<[rowIndex: number, node: ContentTable], T | null>;
type ColumnCallback<T> = Callback<[columnIndex: number, node: ContentTable], T | null>;
type CellCallback<T> = Callback<[rowIndex: number, node: ContentTable, columnIndex: number], T | null>;

/**
 * Table layout: lines, colors and padding as values or callbacks. Callbacks receive the
 * row or column index and the table node (`node.table.body`, `node.table.widths`,
 * `node.table.headerRows`).
 */
export interface CustomTableLayout {
  hLineWidth?: RowCallback<number>;
  vLineWidth?: ColumnCallback<number>;
  hLineColor?: Color | CellCallback<Color>;
  vLineColor?: Color | Callback<[columnIndex: number, node: ContentTable, rowIndex: number], Color | null>;
  hLineStyle?: RowCallback<LineStyle>;
  vLineStyle?: ColumnCallback<LineStyle>;
  paddingLeft?: ColumnCallback<number>;
  paddingRight?: ColumnCallback<number>;
  paddingTop?: RowCallback<number>;
  paddingBottom?: RowCallback<number>;
  fillColor?: Color | PatternFill | CellCallback<Color | PatternFill>;
  fillOpacity?: number | CellCallback<number>;
  defaultBorder?: boolean;
}

export type PredefinedTableLayout = "noBorders" | "headerLineOnly" | "lightHorizontalLines";

/** A predefined or registered layout name, or an inline layout. */
export type TableLayout = PredefinedTableLayout | (string & {}) | CustomTableLayout;

export interface ContentTable extends ContentBase {
  table: Table;
  layout?: TableLayout;
  tableAlignment?: "left" | "center" | "right";
}

// ---------------------------------------------------------------- images and graphics

export interface ImageCover {
  width?: number;
  height?: number;
  align?: "left" | "right" | "center";
  valign?: "top" | "bottom" | "center";
}

export interface ContentImage extends ContentBase, ContentLink {
  /** A name from `images`, a VFS file name, a `data:` URL or an absolute URL. */
  image: string;
  width?: number;
  height?: number;
  fit?: [number, number];
  cover?: ImageCover;
  linkToFile?: Attachment | string;
}

export interface ContentSvg extends ContentBase, ContentLink {
  /** SVG markup, or an element whose `outerHTML` is used. */
  svg: string | { readonly outerHTML: string };
  width?: number;
  height?: number;
  fit?: [number, number];
}

export type CanvasLineCap = "butt" | "round" | "square";
export type CanvasLineJoin = "miter" | "round" | "bevel";

export interface CanvasLineElement {
  /** Default 1. */
  lineWidth?: number;
  /** Stroke color; black when the element has no fill. */
  lineColor?: Color;
  strokeOpacity?: number;
  dash?: Dash & { phase?: number };
  lineJoin?: CanvasLineJoin;
  lineCap?: CanvasLineCap;
}

export interface CanvasFilledElement {
  /** Fill color, or a pattern fill. */
  color?: Color | PatternFill;
  fillOpacity?: number;
  /** Horizontal gradient with evenly spaced colors (`rect` and `ellipse`). */
  linearGradient?: Color[];
}

export interface CanvasRect extends CanvasLineElement, CanvasFilledElement {
  type: "rect";
  x: number;
  y: number;
  w: number;
  h: number;
  /** Corner radius, or `[topLeft, topRight, bottomRight, bottomLeft]`. */
  r?: number | [number, number, number, number];
}

export interface CanvasLine extends CanvasLineElement {
  type: "line";
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}

export interface CanvasPolyline extends CanvasLineElement, CanvasFilledElement {
  type: "polyline";
  points: Array<{ x: number; y: number }>;
  closePath?: boolean;
}

export interface CanvasEllipse extends CanvasLineElement, CanvasFilledElement {
  type: "ellipse";
  /** Center. */
  x: number;
  y: number;
  r1: number;
  /** Required by pdfmake; pdfmake-rs defaults it to `r1`. */
  r2?: number;
}

/** SVG path data. Like pdfmake, the path is drawn in page coordinates, not canvas ones. */
export interface CanvasPath extends CanvasLineElement, CanvasFilledElement {
  type: "path";
  d: string;
}

export type CanvasElement = CanvasRect | CanvasLine | CanvasPolyline | CanvasEllipse | CanvasPath;

/** Vector drawing; the canvas is as wide and tall as the furthest element (paths excluded). */
export interface ContentCanvas extends ContentBase {
  canvas: CanvasElement[];
}

/** QR code. */
export interface ContentQr extends ContentBase {
  qr: string;
  foreground?: Color;
  background?: Color;
  fit?: number;
  version?: number;
  eccLevel?: "L" | "M" | "Q" | "H";
  mode?: "numeric" | "alphanumeric" | "octet";
  mask?: number;
  padding?: number;
}

// ---------------------------------------------------------------- references, TOC, attachments

export interface TableOfContent {
  title?: Content;
  textMargin?: Margins;
  textStyle?: StyleReference;
  numberStyle?: StyleReference;
  id?: string;
  hideEmpty?: boolean;
  sortBy?: "page" | "title";
  sortLocale?: string;
  /** Also adds the entries to the PDF outline. */
  outlines?: boolean;
}

/** Table of contents. */
export interface ContentToc extends ContentBase {
  toc: TableOfContent;
}

/** Page number of the node with this `id`. */
export interface ContentPageReference extends ContentBase {
  pageReference: string;
}

/** Text of the node with this `id`. */
export interface ContentTextReference extends ContentBase {
  textReference: string;
}

export interface Attachment {
  /** VFS file name, `data:` URL, URL (or `{ url, headers }`), or the bytes. */
  src: string | { url: string; headers?: Record<string, string> } | Uint8Array | ArrayBuffer;
  /** File name shown in the viewer (default: the `files` key, or `src`). */
  name?: string;
  description?: string;
  /** Not listed in the document's attachments (default for `attachment` nodes). */
  hidden?: boolean;
  /** `AFRelationship` (default `"Unspecified"`). */
  relationship?: "Source" | "Data" | "Alternative" | "Supplement" | "Unspecified" | (string & {});
  /** MIME type (default: the data URL's). */
  type?: string;
}

/** File attachment annotation (an icon area, `width` 7 and `height` 18 by default). */
export interface ContentAttachment {
  attachment: Attachment | string;
  icon?: "Push" | "GraphPush" | "GraphPushPin" | "PushPin" | "Paperclip" | "PaperclipTag" | "Graph" | "Tag";
  /** Points (the default for other values); typed as `Size` like a column's `width`. */
  width?: Size;
  height?: number;
}

/** Value of a section page setting: a new value, `"inherit"` (from the previous section) or `null` (document default). */
type SectionSetting<T> = T | "inherit" | null;

/** A section: content with its own page size, orientation, margins, header, footer and background. */
export interface ContentSection {
  section: Content;
  pageSize?: SectionSetting<PageSize>;
  pageOrientation?: SectionSetting<PageOrientation>;
  pageMargins?: SectionSetting<Margins>;
  header?: SectionSetting<DynamicContent | Content>;
  footer?: SectionSetting<DynamicContent | Content>;
  background?: SectionSetting<DynamicBackground | Content>;
  watermark?: SectionSetting<string | Watermark>;
}

// ---------------------------------------------------------------- callbacks

/** Page size passed to header, footer and background callbacks. */
export interface ContextPageSize {
  width: number;
  height: number;
  orientation: PageOrientation;
}

export type DynamicContent = (
  currentPage: number,
  pageCount: number,
  pageSize: ContextPageSize,
) => Content | null | undefined;
export type DynamicBackground = (currentPage: number, pageSize: ContextPageSize) => Content | null | undefined;

export interface NodeStartPosition {
  pageNumber: number;
  pageOrientation: PageOrientation;
  pageInnerHeight: number;
  pageInnerWidth: number;
  left: number;
  top: number;
  verticalRatio: number;
  horizontalRatio: number;
}

/** A laid-out node, as passed to `pageBreakBefore`. */
export interface Node {
  id?: string;
  headlineLevel?: number;
  /** The node's text, flattened to a string. */
  text?: string;
  /** Style names of the node. */
  style?: string | string[];
  pageBreak?: PageBreak;
  pageOrientation?: PageOrientation;
  /** Element kind: `"text"`, `"stack"`, `"table"`, `"image"`, ... */
  nodeType: string;
  /** `true` for stack nodes. */
  stack: boolean;
  pageNumbers: number[];
  pages: number;
  startPosition: NodeStartPosition;
}

export interface NodeQueries {
  getFollowingNodesOnPage(): Node[];
  getNodesOnNextPage(): Node[];
  getPreviousNodesOnPage(): Node[];
}

// ---------------------------------------------------------------- document

/** Document information. Other (custom) keys are written too, without their spaces. */
export interface TDocumentInformation {
  title?: string;
  author?: string;
  subject?: string;
  keywords?: string;
  creator?: string;
  producer?: string;
  creationDate?: Date;
  modDate?: Date;
  trapped?: "True" | "False" | "Unknown";
}

export interface DocumentPermissions {
  printing?: "lowResolution" | "highResolution";
  modifying?: boolean;
  copying?: boolean;
  annotating?: boolean;
  fillingForms?: boolean;
  contentAccessibility?: boolean;
  documentAssembly?: boolean;
}

export interface Watermark {
  text: string;
  opacity?: number;
  angle?: number;
  font?: string;
  fontSize?: number;
  color?: Color;
  bold?: boolean;
  italics?: boolean;
}

/** A tiling pattern, drawn in the color of each `[name, color]` fill that uses it. */
export interface Pattern {
  /** `[left, bottom, right, top]` of one cell. */
  boundingBox: [number, number, number, number];
  xStep: number;
  yStep: number;
  /** PDF path operators, such as `"1 w 0 1 m 4 5 l s"` (y grows downwards). */
  pattern: string;
}

/** Entry of the `images` dictionary that needs request headers. */
export interface ImageDefinition {
  url: string;
  headers?: Record<string, string>;
}

export type PDFVersion = "1.3" | "1.4" | "1.5" | "1.6" | "1.7" | "1.7ext3";
export type PDFSubset =
  | "PDF/A-1"
  | "PDF/A-1a"
  | "PDF/A-1b"
  | "PDF/A-2"
  | "PDF/A-2a"
  | "PDF/A-2b"
  | "PDF/A-3"
  | "PDF/A-3a"
  | "PDF/A-3b"
  | "PDF/UA";

export interface TDocumentDefinitions {
  content: Content;
  styles?: StyleDictionary;
  defaultStyle?: Style;
  pageSize?: PageSize;
  pageOrientation?: PageOrientation;
  pageMargins?: Margins;
  header?: DynamicContent | Content;
  footer?: DynamicContent | Content;
  background?: DynamicBackground | Content;
  /** Return `true` to start `currentNode` on a new page. */
  pageBreakBefore?: Callback<[currentNode: Node, nodeQueries: NodeQueries], boolean>;
  /** Named images: a VFS file name, a `data:` URL, a URL, or a URL with headers. */
  images?: Record<string, string | ImageDefinition>;
  info?: TDocumentInformation;
  compress?: boolean;
  userPassword?: string;
  ownerPassword?: string;
  permissions?: DocumentPermissions;
  watermark?: string | Watermark;
  patterns?: Record<string, Pattern>;
  attachments?: Record<string, Attachment>;
  files?: Record<string, Attachment>;
  version?: PDFVersion;
  subset?: PDFSubset;
  tagged?: boolean;
  displayTitle?: boolean;
  language?: string;
  /**
   * pdfmake-rs extension: what to do when an `unbreakable` block is taller than a page.
   * `"allowBreak"` (default, like pdfmake) splits it; `"error"` fails the document.
   */
  unbreakableOverflow?: "allowBreak" | "error";
}

/** `TDocumentDefinitions` (the name used by pdfmake's types). */
export type DocumentDefinition = TDocumentDefinitions;
