import type { Chat, GeneratorController } from "@lmstudio/sdk";
import { configSchematics, globalConfigSchematics } from "./config";
import { convertChatToOpenAIMessages, convertToolDefinitions } from "./messages";
import { normalizeServerUrl, serverManager } from "./server";
import { OpenAISSEParser, type StreamEvent } from "./sse";

interface ModelsListResponse {
  data?: Array<{ id?: string }>;
}

async function resolveModelId(
  serverUrl: string,
  perChatModel: string,
  globalDefaultModel: string,
  abortSignal: AbortSignal,
): Promise<string> {
  const explicit = perChatModel.trim() || globalDefaultModel.trim();
  if (explicit.length > 0) {
    return explicit;
  }

  const res = await fetch(`${serverUrl}/inference/v1/models`, { signal: abortSignal });
  if (!res.ok) {
    throw new Error(`Failed to query Magnitude models (${res.status} ${res.statusText}).`);
  }
  const body = (await res.json()) as ModelsListResponse;
  const firstId = body.data?.find((item) => typeof item.id === "string" && item.id.length > 0)?.id;
  if (!firstId) {
    throw new Error(
      "No models found in Magnitude. Run `magnitude models recommend` and `magnitude models pull <model-id>` first.",
    );
  }
  return firstId;
}

function dispatchStreamEvent(ctl: GeneratorController, event: StreamEvent): void {
  switch (event.type) {
    case "fragment":
      ctl.fragmentGenerated(event.content, { reasoningType: event.reasoningType });
      break;
    case "toolCallStarted":
      ctl.toolCallGenerationStarted(
        event.toolCallId !== undefined ? { toolCallId: event.toolCallId } : undefined,
      );
      break;
    case "toolCallName":
      ctl.toolCallGenerationNameReceived(event.name);
      break;
    case "toolCallArgFragment":
      ctl.toolCallGenerationArgumentFragmentGenerated(event.content);
      break;
    case "toolCallEnded":
      ctl.toolCallGenerationEnded(event.request);
      break;
    case "toolCallFailed":
      ctl.toolCallGenerationFailed(event.error);
      break;
  }
}

export async function generate(ctl: GeneratorController, history: Chat): Promise<void> {
  const chatConfig = ctl.getPluginConfig(configSchematics);
  const globalConfig = ctl.getGlobalPluginConfig(globalConfigSchematics);

  const serverUrl = normalizeServerUrl(globalConfig.get("serverUrl"));
  const idleTimeoutMinutes = globalConfig.get("idleTimeoutMinutes");
  const unloadLmStudioModels = globalConfig.get("unloadLmStudioModels");

  if (unloadLmStudioModels) {
    const loaded = await ctl.client.llm.listLoaded();
    await Promise.all(loaded.map((model) => model.unload()));
  }

  await serverManager.ensureServer(serverUrl, idleTimeoutMinutes, ctl.abortSignal);

  const model = await resolveModelId(
    serverUrl,
    chatConfig.get("model"),
    globalConfig.get("defaultModel"),
    ctl.abortSignal,
  );
  const messages = await convertChatToOpenAIMessages(history, ctl.client);
  const tools = convertToolDefinitions(ctl.getToolDefinitions());
  const temperature = chatConfig.get("temperature");
  const maxTokens = chatConfig.get("maxTokens");

  const body: Record<string, unknown> = {
    model,
    messages,
    temperature,
    stream: true,
    ...(maxTokens > 0 ? { max_tokens: maxTokens } : {}),
    ...(tools !== undefined ? { tools } : {}),
  };

  const response = await fetch(`${serverUrl}/inference/v1/chat/completions`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: ctl.abortSignal,
  });

  if (!response.ok) {
    const errorText = await response.text().catch(() => "");
    throw new Error(
      `Magnitude request failed (${response.status} ${response.statusText})${errorText ? `: ${errorText}` : ""}`,
    );
  }

  if (!response.body) {
    throw new Error("Magnitude returned an empty response body.");
  }

  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  const parser = new OpenAISSEParser();

  try {
    while (true) {
      if (ctl.abortSignal.aborted) {
        throw ctl.abortSignal.reason ?? new Error("Generation aborted");
      }
      const { value, done } = await reader.read();
      if (done) break;
      const chunk = decoder.decode(value, { stream: true });
      for (const event of parser.pushText(chunk)) {
        dispatchStreamEvent(ctl, event);
      }
    }

    const tail = decoder.decode();
    if (tail.length > 0) {
      for (const event of parser.pushText(tail)) {
        dispatchStreamEvent(ctl, event);
      }
    }
    for (const event of parser.finish()) {
      dispatchStreamEvent(ctl, event);
    }
  } finally {
    reader.releaseLock();
    serverManager.touchActivity(idleTimeoutMinutes);
  }
}
