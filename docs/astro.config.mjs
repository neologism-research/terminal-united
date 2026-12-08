// @ts-check
import starlight from "@astrojs/starlight";
import { defineConfig } from "astro/config";

export default defineConfig({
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
            { label: "Integration surfaces", slug: "architecture/integration" },
            { label: "Presence model", slug: "architecture/presence" },
          ],
        },
        { label: "Decisions", slug: "decisions" },
        { label: "Roadmap", slug: "roadmap" },
      ],
    }),
  ],
});
