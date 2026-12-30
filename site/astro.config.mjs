import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

export default defineConfig({
  site: 'https://1bharath-yadav.github.io',
  base: '/vayu',
  integrations: [
    starlight({
      title: 'Vayu',
      description: 'Cross-platform Rust automation CLI, daemon, and Rune UI for Linux, Windows, and Android.',
      logo: {
        src: './src/assets/vayu.svg',
        alt: 'Vayu',
      },
      favicon: '/favicon.svg',
      social: [
        {
          icon: 'github',
          label: 'GitHub',
          href: 'https://github.com/1bharath-yadav/vayu',
        },
      ],
      editLink: {
        baseUrl: 'https://github.com/1bharath-yadav/vayu/edit/main/site/',
      },
      customCss: ['./src/styles/custom.css'],
      sidebar: [
        {
          label: 'Start',
          items: [
            { slug: 'start/install' },
            { slug: 'start/quickstart' },
          ],
        },
        {
          label: 'Guides',
          items: [
            { slug: 'guides/desktop-app' },
            { slug: 'guides/linux-hyprland' },
            { slug: 'guides/windows' },
            { slug: 'guides/android-termux' },
            { slug: 'guides/agents-permissions' },
            { slug: 'guides/voice-live' },
            { slug: 'guides/swarm-dots' },
            { slug: 'guides/artifacts' },
            { slug: 'guides/packaging-releases' },
          ],
        },
        {
          label: 'Reference',
          items: [
            { slug: 'reference/cli' },
            { slug: 'reference/config' },
            { slug: 'reference/models' },
            { slug: 'reference/platforms' },
            { slug: 'reference/rpc' },
          ],
        },
        {
          label: 'Explain',
          items: [
            { slug: 'explain/architecture' },
            { slug: 'explain/perception' },
            { slug: 'explain/agent-bridge' },
          ],
        },
      ],
    }),
  ],
});
