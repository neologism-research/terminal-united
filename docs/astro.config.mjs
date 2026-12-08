// @ts-check
import starlight from "@astrojs/starlight";
import { defineConfig } from "astro/config";

export default defineConfig({
  site: "https://terminal-united.neologism.cc",
  integrations: [
    starlight({
      title: "Terminal United",
      description:
        "Design and architecture for a social terminal hangout that lives beside your coding agent.",
      sidebar: [
        {
          label: "Start here",
          items: [
            { label: "Vision", slug: "vision" },
            { label: "What it is", slug: "overview/what-is-it" },
            { label: "A session", slug: "overview/session-loop" },
          ],
        },
        {
          label: "Architecture",
          items: [
            { label: "System", slug: "architecture/system" },
            { label: "Networking", slug: "architecture/networking" },
            { label: "World and maps", slug: "architecture/world" },
            { label: "Chat & identity", slug: "architecture/chat-and-identity" },
            { label: "Minigames & economy", slug: "architecture/minigames" },
            { label: "UI & layouts", slug: "architecture/ui" },
            { label: "Integration surfaces", slug: "architecture/integration" },
            { label: "Presence model", slug: "architecture/presence" },
          ],
        },
        { label: "Operations", slug: "operations" },
        { label: "Decisions", slug: "decisions" },
        { label: "Roadmap", slug: "roadmap" },
      ],
    }),
  ],
});
