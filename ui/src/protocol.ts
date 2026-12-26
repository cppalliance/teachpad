// Runtime validation and wire shapes come from the Rust frame types.
import type * as z from "zod";
import {
  pageContext as pageSchema,
  serverFrame,
  type studentFrame,
} from "./wire.generated";

export type ServerFrame = z.infer<typeof serverFrame>;
export type PageFrame = Extract<ServerFrame, { type: "page" }>;
export type ChatFrame = Extract<ServerFrame, { type: "chat" }>;
export type ChatEntry = ChatFrame["entries"][number];
export type Page = PageFrame["page"];
export type PageNumber = Page["number"];
export type Block = Page["blocks"][number];
export type BlockId = Block["id"];
export type ExpositionBlock = Extract<Block, { kind: "exposition" }>;
export type CalloutBlock = Extract<Block, { kind: "callout" }>;
export type ChoiceQuizBlock = Extract<Block, { kind: "choice_quiz" }>;
export type ResponseQuizBlock = Extract<Block, { kind: "response_quiz" }>;
export type BarChartBlock = Extract<Block, { kind: "bar_chart" }>;
export type TreeDiagramBlock = Extract<Block, { kind: "tree_diagram" }>;
export type TimelineBlock = Extract<Block, { kind: "timeline" }>;
export type ProgressBlock = Extract<Block, { kind: "progress" }>;
export type SuccessBlock = Extract<Block, { kind: "success" }>;

/** Validated snapshot of the lesson page at the time of a request. */
export const pageContext = pageSchema;
export type PageContext = z.infer<typeof pageContext>;

// Rust accepts either field during parsing and rejects ambiguous answers
// in Session::submit. Make the wrong shape unrepresentable at send sites.
type Incoming = z.infer<typeof studentFrame>;
type Answer = Extract<Incoming, { type: "answer" }>;
export type StudentFrame =
  | Exclude<Incoming, Answer>
  | (Answer &
      (
        | { picks: NonNullable<Answer["picks"]>; text?: never }
        | { text: NonNullable<Answer["text"]>; picks?: never }
      ));

/** Sends one student frame to the server. */
export type SendFrame = (frame: StudentFrame) => void;

/** A frame that passed its schema, or the reason it did not. */
export type ParsedFrame =
  { ok: true; frame: ServerFrame } | { ok: false; problem: string };

/**
 * Reads one message from the server. A message that is not JSON, or that
 * fails its schema, comes back as a problem that names the failing field.
 */
export function parseFrame(data: unknown): ParsedFrame {
  if (typeof data !== "string") {
    return { ok: false, problem: "the message is not text" };
  }
  let value: unknown;
  try {
    value = JSON.parse(data);
  } catch {
    return { ok: false, problem: "the message is not JSON" };
  }
  const parsed = serverFrame.safeParse(value);
  if (parsed.success) {
    return { ok: true, frame: parsed.data };
  }
  const issue = parsed.error.issues[0];
  if (issue === undefined) {
    return { ok: false, problem: "the frame fails its schema" };
  }
  const field = issue.path.length === 0 ? "frame" : issue.path.join(".");
  return { ok: false, problem: `${field}: ${issue.message}` };
}
