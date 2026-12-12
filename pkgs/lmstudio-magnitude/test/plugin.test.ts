import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { Chat, FileHandle, type FilesNamespace, type LMStudioClient, type LLMTool } from "@lmstudio/sdk";
import { convertChatToOpenAIMessages, convertToolDefinitions } from "../src/messages";
import { createServerManager } from "../src/server";
import { OpenAISSEParser } from "../src/sse";

test("convertChatToOpenAIMessages handles system, user text + image, assistant tool calls, and tool results", async () => {
  const dir = mkdtempSync(join(tmpdir(), "lms-mag-msg-"));
  try {
    const imgPath = join(dir, "sample.png");
    const pngBytes = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
    writeFileSync(imgPath, pngBytes);

    const fakeFiles = {
      getLocalFileAbsolutePath: async () => ({ path: imgPath }),
    } as unknown as FilesNamespace;
    const fakeFile = new FileHandle(fakeFiles, "local:sample.png", "image", pngBytes.length, "sample.png");
    const fakeClient = { files: fakeFiles } as unknown as LMStudioClient;

    const chat = Chat.empty();
    chat.append("system", "Be concise.");
    chat.append({ role: "user", content: "Look at this.", images: [fakeFile] });
    chat.append({
      role: "assistant",
      content: [
        { type: "text", text: "Checking now." },
        {
          type: "toolCallRequest",
          toolCallRequest: {
            id: "call_abc",
            type: "function",
            name: "read_file",
            arguments: { path: "/tmp/a.txt" },
          },
        },
      ],
    });
    chat.append({
      role: "tool",
      content: [
        {
          type: "toolCallResult",
          toolCallId: "call_abc",
          content: "hello world",
        },
      ],
    });

    const messages = await convertChatToOpenAIMessages(chat, fakeClient);
    assert.deepEqual(messages, [
      { role: "system", content: "Be concise." },
      {
        role: "user",
        content: [
          { type: "text", text: "Look at this." },
          {
            type: "image_url",
            image_url: { url: `data:image/png;base64,${pngBytes.toString("base64")}` },
          },
        ],
      },
      {
        role: "assistant",
        content: "Checking now.",
        tool_calls: [
          {
            id: "call_abc",
            type: "function",
            function: { name: "read_file", arguments: '{"path":"/tmp/a.txt"}' },
          },
        ],
      },
      {
        role: "tool",
        tool_call_id: "call_abc",
        content: "hello world",
      },
    ]);

    const tools: LLMTool[] = [
      {
        type: "function",
        function: {
          name: "read_file",
          description: "Read a file",
          parameters: { type: "object", properties: { path: { type: "string" } }, required: ["path"] },
        },
      },
    ];
    assert.deepEqual(convertToolDefinitions(tools), tools);
    assert.equal(convertToolDefinitions([]), undefined);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("OpenAISSEParser handles reasoning_content and chunk-split <think> tags", () => {
  const parser = new OpenAISSEParser();
  const events = [
    ...parser.pushText('data: {"choices":[{"delta":{"reasoning_content":"step1"}}]}\n\n'),
    ...parser.pushText('data: {"choices":[{"delta":{"content":"<thi"}}]}\n\n'),
    ...parser.pushText('data: {"choices":[{"delta":{"content":"nk>inner"}}]}\n\n'),
    ...parser.pushText('data: {"choices":[{"delta":{"content":"</th"}}]}\n\n'),
    ...parser.pushText('data: {"choices":[{"delta":{"content":"ink>final"}}]}\n\n'),
    ...parser.pushText("data: [DONE]\n\n"),
    ...parser.finish(),
  ];

  assert.deepEqual(events, [
    { type: "fragment", content: "step1", reasoningType: "reasoning" },
    { type: "fragment", content: "<think>", reasoningType: "reasoningStartTag" },
    { type: "fragment", content: "inner", reasoningType: "reasoning" },
    { type: "fragment", content: "</think>", reasoningType: "reasoningEndTag" },
    { type: "fragment", content: "final", reasoningType: "none" },
  ]);
});

test("OpenAISSEParser handles streaming tool calls and malformed JSON errors", () => {
  const parser = new OpenAISSEParser();
  const events = [
    ...parser.pushText(
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","function":{"name":"sum","arguments":""}}]}}]}\n\n',
    ),
    ...parser.pushText(
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\\"a\\":1,"}}]}}]}\n\n',
    ),
    ...parser.pushText(
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\\"b\\":2}"}}]},"finish_reason":"tool_calls"}]}\n\n',
    ),
    ...parser.finish(),
  ];

  assert.deepEqual(events, [
    { type: "toolCallStarted", toolCallId: "tc1" },
    { type: "toolCallName", name: "sum" },
    { type: "toolCallArgFragment", content: '{"a":1,' },
    { type: "toolCallArgFragment", content: '"b":2}' },
    {
      type: "toolCallEnded",
      request: { type: "function", id: "tc1", name: "sum", arguments: { a: 1, b: 2 } },
    },
  ]);

  const badParser = new OpenAISSEParser();
  const badEvents = [
    ...badParser.pushText(
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc2","function":{"name":"bad","arguments":"{broken"}}]},"finish_reason":"tool_calls"}]}\n\n',
    ),
    ...badParser.finish(),
  ];
  assert.equal(badEvents[0].type, "toolCallStarted");
  assert.equal(badEvents[1].type, "toolCallName");
  assert.equal(badEvents[2].type, "toolCallArgFragment");
  assert.equal(badEvents[3].type, "toolCallFailed");
});

test("serverManager reuses an existing healthy server without shutting it down", async () => {
  const server = http.createServer((req, res) => {
    if (req.url === "/health") {
      res.writeHead(200);
      res.end("ok");
      return;
    }
    res.writeHead(404);
    res.end();
  });

  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    assert.ok(address && typeof address === "object");
    const url = `http://127.0.0.1:${address.port}`;

    const mgr = createServerManager({ bin: "/nonexistent-binary" });
    await mgr.ensureServer(url, 10);
    assert.equal(mgr.isManagedRunning(), false);
    mgr.shutdown();
    assert.equal(server.listening, true);
  } finally {
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }
});

test("serverManager spawns a local server, waits for /health, and terminates on shutdown and idle", async () => {
  const dir = mkdtempSync(join(tmpdir(), "lms-mag-srv-"));
  const scriptPath = join(dir, "mock-server.js");

  // Pick a free ephemeral port first by briefly binding, or let mock-server bind?
  // Because ensureServer needs the target URL up front, reserve a port and close it first.
  const probe = http.createServer();
  await new Promise<void>((resolve) => probe.listen(0, "127.0.0.1", resolve));
  const addr = probe.address();
  assert.ok(addr && typeof addr === "object");
  const port = addr.port;
  await new Promise<void>((resolve) => probe.close(() => resolve()));

  writeFileSync(
    scriptPath,
    `
const http = require("node:http");
const server = http.createServer((req, res) => {
  if (req.url === "/health") {
    res.writeHead(200);
    res.end("ok");
    return;
  }
  res.writeHead(404);
  res.end();
});
setTimeout(() => {
  server.listen(${port}, "127.0.0.1");
}, 150);
process.on("SIGTERM", () => {
  server.close(() => process.exit(0));
});
`,
  );

  try {
    const url = `http://127.0.0.1:${port}`;
    const mgr = createServerManager({
      bin: process.execPath,
      args: [scriptPath],
      pollIntervalMs: 50,
      startupTimeoutMs: 5000,
      forceKillGraceMs: 500,
    });

    await mgr.ensureServer(url, 0.004); // ~240ms idle timeout
    assert.equal(mgr.isManagedRunning(), true);

    // Wait for idle timeout to kill the mock server.
    await new Promise((resolve) => setTimeout(resolve, 600));
    assert.equal(mgr.isManagedRunning(), false);

    // Start again and verify explicit shutdown.
    await mgr.ensureServer(url, 0);
    assert.equal(mgr.isManagedRunning(), true);
    mgr.shutdown();
    await new Promise((resolve) => setTimeout(resolve, 200));
    assert.equal(mgr.isManagedRunning(), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
