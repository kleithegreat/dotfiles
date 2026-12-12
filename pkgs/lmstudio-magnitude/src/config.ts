import { createConfigSchematics } from "@lmstudio/sdk";

export const configSchematics = createConfigSchematics()
  .field(
    "model",
    "string",
    {
      displayName: "Model",
      subtitle: "Magnitude model ID (blank uses the global default or first available model).",
      placeholder: "qwen4-35b-a3b",
    },
    "",
  )
  .field(
    "temperature",
    "numeric",
    {
      displayName: "Temperature",
      slider: { min: 0, max: 2, step: 0.05 },
    },
    0.7,
  )
  .field(
    "maxTokens",
    "numeric",
    {
      displayName: "Max Tokens",
      subtitle: "0 lets Magnitude use the model default.",
      int: true,
      min: 0,
    },
    0,
  )
  .build();

export const globalConfigSchematics = createConfigSchematics()
  .field(
    "defaultModel",
    "string",
    {
      displayName: "Default Model",
      subtitle: "Fallback Magnitude model ID when per-chat Model is blank.",
      placeholder: "qwen4-35b-a3b",
    },
    "",
  )
  .field(
    "idleTimeoutMinutes",
    "numeric",
    {
      displayName: "Idle Timeout (minutes)",
      subtitle: "Stop a plugin-started Magnitude server after inactivity (0 = keep until LM Studio exits).",
      int: true,
      min: 0,
    },
    30,
  )
  .field(
    "unloadLmStudioModels",
    "boolean",
    {
      displayName: "Unload LM Studio Models First",
      subtitle: "Free VRAM by unloading local llama.cpp models before calling Magnitude.",
    },
    true,
  )
  .field(
    "serverUrl",
    "string",
    {
      displayName: "Magnitude Server URL",
      subtitle: "Local or remote Magnitude base URL.",
    },
    "http://127.0.0.1:10100",
  )
  .build();
