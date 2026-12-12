import { readFile } from "node:fs/promises";
import { extname } from "node:path";
import type { Chat, ChatMessage, FileHandle, LMStudioClient, LLMTool } from "@lmstudio/sdk";

export type OpenAIContentPart =
  | { type: "text"; text: string }
  | { type: "image_url"; image_url: { url: string } };

export interface OpenAIToolCall {
  id: string;
  type: "function";
  function: {
    name: string;
    arguments: string;
  };
}

export type OpenAIMessage =
  | { role: "system"; content: string }
  | { role: "user"; content: string | OpenAIContentPart[] }
  | { role: "assistant"; content: string | null; tool_calls?: OpenAIToolCall[] }
  | { role: "tool"; tool_call_id: string; content: string };

export interface OpenAITool {
  type: "function";
  function: {
    name: string;
    description?: string;
    parameters?: Record<string, unknown>;
  };
}

function inferImageMimeType(filePath: string): string {
  switch (extname(filePath).toLowerCase()) {
    case ".png":
      return "image/png";
    case ".jpg":
    case ".jpeg":
      return "image/jpeg";
    case ".webp":
      return "image/webp";
    case ".gif":
      return "image/gif";
    default:
      return "image/png";
  }
}

async function encodeImageFile(file: FileHandle): Promise<OpenAIContentPart> {
  const filePath = await file.getFilePath();
  const data = await readFile(filePath);
  const mime = inferImageMimeType(filePath);
  return {
    type: "image_url",
    image_url: { url: `data:${mime};base64,${data.toString("base64")}` },
  };
}

async function convertUserMessage(
  msg: ChatMessage,
  client: LMStudioClient,
): Promise<OpenAIMessage> {
  const text = msg.getText();
  const imageFiles = msg.getFiles(client).filter((file) => file.isImage());
  if (imageFiles.length === 0) {
    return { role: "user", content: text };
  }

  const parts: OpenAIContentPart[] = [];
  if (text.length > 0) {
    parts.push({ type: "text", text });
  }
  for (const image of imageFiles) {
    parts.push(await encodeImageFile(image));
  }
  return { role: "user", content: parts };
}

function convertAssistantMessage(msg: ChatMessage): OpenAIMessage {
  const text = msg.getText();
  const toolRequests = msg.getToolCallRequests();
  if (toolRequests.length === 0) {
    return { role: "assistant", content: text };
  }

  const toolCalls: OpenAIToolCall[] = toolRequests.map((req, index) => ({
    id: req.id ?? `call_${index}`,
    type: "function",
    function: {
      name: req.name,
      arguments: JSON.stringify(req.arguments ?? {}),
    },
  }));

  return {
    role: "assistant",
    content: text.length > 0 ? text : null,
    tool_calls: toolCalls,
  };
}

export async function convertChatToOpenAIMessages(
  history: Chat,
  client: LMStudioClient,
): Promise<OpenAIMessage[]> {
  const out: OpenAIMessage[] = [];

  for (const msg of history.getMessagesArray()) {
    const role = msg.getRole();
    if (role === "system") {
      out.push({ role: "system", content: msg.getText() });
    } else if (role === "user") {
      out.push(await convertUserMessage(msg, client));
    } else if (role === "assistant") {
      out.push(convertAssistantMessage(msg));
    } else if (role === "tool") {
      const results = msg.getToolCallResults();
      for (let i = 0; i < results.length; i++) {
        const res = results[i];
        out.push({
          role: "tool",
          tool_call_id: res.toolCallId ?? `call_${i}`,
          content: res.content,
        });
      }
    }
  }

  return out;
}

export function convertToolDefinitions(tools: Array<LLMTool>): OpenAITool[] | undefined {
  if (tools.length === 0) return undefined;
  return tools.map((tool) => ({
    type: "function",
    function: {
      name: tool.function.name,
      ...(tool.function.description !== undefined ? { description: tool.function.description } : {}),
      ...(tool.function.parameters !== undefined ? { parameters: tool.function.parameters } : {}),
    },
  }));
}
