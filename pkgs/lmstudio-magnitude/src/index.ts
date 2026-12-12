import type { PluginContext } from "@lmstudio/sdk";
import { configSchematics, globalConfigSchematics } from "./config";
import { generate } from "./generator";
import { serverManager } from "./server";

let hooksInstalled = false;

function installShutdownHooks(): void {
  if (hooksInstalled) return;
  hooksInstalled = true;

  const stop = () => {
    serverManager.shutdown();
  };

  process.once("exit", stop);
  process.once("beforeExit", stop);

  for (const sig of ["SIGTERM", "SIGINT", "SIGHUP"] as const) {
    process.once(sig, () => {
      stop();
      process.exit(0);
    });
  }
}

export async function main(context: PluginContext): Promise<void> {
  installShutdownHooks();
  context.withConfigSchematics(configSchematics);
  context.withGlobalConfigSchematics(globalConfigSchematics);
  context.withGenerator(generate);
}
