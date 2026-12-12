import type { LLMPredictionFragmentReasoningType, ToolCallRequest } from "@lmstudio/sdk";

export type StreamEvent =
  | { type: "fragment"; content: string; reasoningType: LLMPredictionFragmentReasoningType }
  | { type: "toolCallStarted"; toolCallId?: string }
  | { type: "toolCallName"; name: string }
  | { type: "toolCallArgFragment"; content: string }
  | { type: "toolCallEnded"; request: ToolCallRequest }
  | { type: "toolCallFailed"; error: Error };

interface OpenAISSEToolCallDelta {
  index?: number;
  id?: string;
  function?: {
    name?: string;
    arguments?: string;
  };
}

interface OpenAISSEChoice {
  delta?: {
    content?: string | null;
    reasoning_content?: string | null;
    reasoning?: string | null;
    tool_calls?: OpenAISSEToolCallDelta[];
  };
  finish_reason?: string | null;
}

interface OpenAISSEChunk {
  choices?: OpenAISSEChoice[];
  error?: { message?: string };
}

interface ActiveToolCall {
  id?: string;
  name: string;
  nameEmitted: boolean;
  args: string;
  ended: boolean;
}

const THINK_OPEN = "<think>";
const THINK_CLOSE = "</think>";

function longestSuffixPrefixLen(text: string, tag: string): number {
  const maxCheck = Math.min(text.length, tag.length - 1);
  for (let len = maxCheck; len > 0; len--) {
    if (text.endsWith(tag.slice(0, len))) {
      return len;
    }
  }
  return 0;
}

export class ThinkTagSplitter {
  private insideThink = false;
  private pending = "";

  push(chunk: string): StreamEvent[] {
    if (chunk.length === 0) return [];
    const events: StreamEvent[] = [];
    this.pending += chunk;

    while (this.pending.length > 0) {
      const targetTag = this.insideThink ? THINK_CLOSE : THINK_OPEN;
      const idx = this.pending.indexOf(targetTag);
      const emitType: LLMPredictionFragmentReasoningType = this.insideThink ? "reasoning" : "none";

      if (idx !== -1) {
        if (idx > 0) {
          events.push({ type: "fragment", content: this.pending.slice(0, idx), reasoningType: emitType });
        }
        events.push({
          type: "fragment",
          content: targetTag,
          reasoningType: this.insideThink ? "reasoningEndTag" : "reasoningStartTag",
        });
        this.insideThink = !this.insideThink;
        this.pending = this.pending.slice(idx + targetTag.length);
        continue;
      }

      const holdLen = longestSuffixPrefixLen(this.pending, targetTag);
      const readyLen = this.pending.length - holdLen;
      if (readyLen > 0) {
        events.push({ type: "fragment", content: this.pending.slice(0, readyLen), reasoningType: emitType });
        this.pending = this.pending.slice(readyLen);
      }
      break;
    }

    return events;
  }

  finish(): StreamEvent[] {
    if (this.pending.length === 0) return [];
    const content = this.pending;
    this.pending = "";
    return [{ type: "fragment", content, reasoningType: this.insideThink ? "reasoning" : "none" }];
  }
}

export class OpenAISSEParser {
  private lineBuffer = "";
  private dataLines: string[] = [];
  private readonly thinkSplitter = new ThinkTagSplitter();
  private readonly toolCalls = new Map<number, ActiveToolCall>();

  pushText(chunk: string): StreamEvent[] {
    const events: StreamEvent[] = [];
    this.lineBuffer += chunk;

    let newlineIdx = this.lineBuffer.indexOf("\n");
    while (newlineIdx !== -1) {
      const rawLine = this.lineBuffer.slice(0, newlineIdx);
      this.lineBuffer = this.lineBuffer.slice(newlineIdx + 1);
      const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
      events.push(...this.processLine(line));
      newlineIdx = this.lineBuffer.indexOf("\n");
    }

    return events;
  }

  finish(): StreamEvent[] {
    const events: StreamEvent[] = [];
    if (this.lineBuffer.length > 0) {
      const line = this.lineBuffer.endsWith("\r")
        ? this.lineBuffer.slice(0, -1)
        : this.lineBuffer;
      this.lineBuffer = "";
      events.push(...this.processLine(line));
    }
    if (this.dataLines.length > 0) {
      events.push(...this.flushEvent());
    }
    events.push(...this.thinkSplitter.finish());
    events.push(...this.finalizeToolCalls());
    return events;
  }

  private processLine(line: string): StreamEvent[] {
    if (line === "") {
      return this.flushEvent();
    }
    if (line.startsWith(":")) {
      return [];
    }
    if (line.startsWith("data:")) {
      const value = line.slice(5);
      this.dataLines.push(value.startsWith(" ") ? value.slice(1) : value);
    }
    return [];
  }

  private flushEvent(): StreamEvent[] {
    if (this.dataLines.length === 0) return [];
    const payload = this.dataLines.join("\n").trim();
    this.dataLines = [];

    if (payload === "" || payload === "[DONE]") {
      return payload === "[DONE]" ? this.finalizeToolCalls() : [];
    }

    const parsed = JSON.parse(payload) as OpenAISSEChunk;
    if (parsed.error) {
      throw new Error(parsed.error.message ?? "Upstream inference error");
    }

    const events: StreamEvent[] = [];
    for (const choice of parsed.choices ?? []) {
      const delta = choice.delta;
      if (delta) {
        const reasoning = delta.reasoning_content ?? delta.reasoning;
        if (typeof reasoning === "string" && reasoning.length > 0) {
          events.push({ type: "fragment", content: reasoning, reasoningType: "reasoning" });
        }
        if (typeof delta.content === "string" && delta.content.length > 0) {
          events.push(...this.thinkSplitter.push(delta.content));
        }
        if (Array.isArray(delta.tool_calls)) {
          for (const tc of delta.tool_calls) {
            events.push(...this.processToolDelta(tc));
          }
        }
      }
      if (choice.finish_reason !== undefined && choice.finish_reason !== null) {
        events.push(...this.thinkSplitter.finish());
        events.push(...this.finalizeToolCalls());
      }
    }

    return events;
  }

  private processToolDelta(tc: OpenAISSEToolCallDelta): StreamEvent[] {
    const events: StreamEvent[] = [];
    const index = tc.index ?? 0;
    let entry = this.toolCalls.get(index);

    if (!entry) {
      entry = {
        id: tc.id,
        name: "",
        nameEmitted: false,
        args: "",
        ended: false,
      };
      this.toolCalls.set(index, entry);
      events.push({
        type: "toolCallStarted",
        ...(tc.id !== undefined ? { toolCallId: tc.id } : {}),
      });
    } else if (tc.id && !entry.id) {
      entry.id = tc.id;
    }

    if (tc.function?.name) {
      entry.name += tc.function.name;
    }

    if (tc.function?.arguments !== undefined && tc.function.arguments.length > 0) {
      if (!entry.nameEmitted && entry.name.length > 0) {
        entry.nameEmitted = true;
        events.push({ type: "toolCallName", name: entry.name });
      }
      entry.args += tc.function.arguments;
      events.push({ type: "toolCallArgFragment", content: tc.function.arguments });
    }

    return events;
  }

  private finalizeToolCalls(): StreamEvent[] {
    const events: StreamEvent[] = [];
    const sortedIndices = [...this.toolCalls.keys()].sort((a, b) => a - b);

    for (const index of sortedIndices) {
      const entry = this.toolCalls.get(index)!;
      if (entry.ended) continue;
      entry.ended = true;

      if (!entry.nameEmitted && entry.name.length > 0) {
        entry.nameEmitted = true;
        events.push({ type: "toolCallName", name: entry.name });
      }

      if (entry.name.length === 0) {
        events.push({
          type: "toolCallFailed",
          error: new Error(`Tool call at index ${index} completed without a function name`),
        });
        continue;
      }

      const rawArgs = entry.args.trim();
      try {
        const parsedArgs = rawArgs.length === 0 ? {} : JSON.parse(rawArgs);
        if (parsedArgs === null || typeof parsedArgs !== "object" || Array.isArray(parsedArgs)) {
          throw new Error("Tool arguments must decode to a JSON object");
        }
        events.push({
          type: "toolCallEnded",
          request: {
            type: "function",
            name: entry.name,
            arguments: parsedArgs as Record<string, unknown>,
            ...(entry.id !== undefined ? { id: entry.id } : {}),
          },
        });
      } catch (err) {
        events.push({
          type: "toolCallFailed",
          error: err instanceof Error ? err : new Error(String(err)),
        });
      }
    }

    return events;
  }
}
