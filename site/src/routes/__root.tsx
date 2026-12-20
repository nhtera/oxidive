// SPDX-License-Identifier: Apache-2.0

import { createRootRoute, HeadContent, Outlet, Scripts, useRouterState } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { SiteFooter } from "@/components/site/site-footer";
import { SiteHeader } from "@/components/site/site-header";
import { strings } from "@/content/strings";
import { fontPreloads } from "@/styles/fonts";
import siteCss from "@/styles/site.css?url";

export const Route = createRootRoute({
  head: ({ matches }) => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" },
      { name: "color-scheme", content: "dark" },
      // The not-found state (a docs link to a page that does not exist, on
      // client navigation) gets the 404 page's title and noindex.
      ...(matches.some((m) => m.status === "notFound" || ("globalNotFound" in m && m.globalNotFound))
        ? [{ title: strings.notFound.metaTitle }, { name: "robots", content: "noindex" }]
        : [{ title: strings.site.title }, { name: "description", content: strings.site.description }]),
    ],
    links: [...fontPreloads, { rel: "stylesheet", href: siteCss }, { rel: "icon", href: "/favicon.svg", type: "image/svg+xml" }, { rel: "apple-touch-icon", href: "/apple-touch-icon.png" }],
  }),
  component: RootComponent,
});

function RootComponent() {
  return (
    <RootDocument>
      <Outlet />
    </RootDocument>
  );
}

function RootDocument({ children }: { children: ReactNode }) {
  // The share card is captured on its own, without the site chrome.
  const bare = useRouterState({ select: (s) => s.location.pathname === "/og-card" });
  return (
    // Dark only, like the app.
    <html lang="en" data-theme="dark">
      <head>
        <HeadContent />
        <meta name="theme-color" content="#0E1013" />
      </head>
      <body>
        {bare ? null : <SiteHeader />}
        {children}
        {bare ? null : <SiteFooter />}
        <Scripts />
      </body>
    </html>
  );
}
