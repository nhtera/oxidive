// SPDX-License-Identifier: Apache-2.0

import { createFileRoute } from "@tanstack/react-router";
import { AppStrip } from "@/components/landing/app-strip";
import { Bento } from "@/components/landing/bento";
import { CompareTable } from "@/components/landing/compare-table";
import { FaqSection } from "@/components/landing/faq";
import { GetBand } from "@/components/landing/get-band";
import { Hero } from "@/components/landing/hero";
import { useLandingMotion } from "@/components/landing/motion";
import { MeasuredBand } from "@/components/landing/measured-band";
import { PrivacyBand } from "@/components/landing/privacy-band";
import { Showcase } from "@/components/landing/showcase";
import { StepsBand } from "@/components/landing/steps-band";
import { FAQ } from "@/content/faq";
import { strings } from "@/content/strings";
import { faqPage, jsonForScript, softwareApplication } from "@/lib/json-ld";
import { pageHead } from "@/lib/seo";

// Structured data: an inline script, hashed into this page's CSP at build time.
const JSON_LD = jsonForScript([softwareApplication({ name: strings.site.name, description: strings.site.description }), faqPage(FAQ)]);

export const Route = createFileRoute("/")({
  head: () => ({
    ...pageHead({ title: strings.site.title, description: strings.site.description, path: "/" }),
    scripts: [{ type: "application/ld+json", children: JSON_LD }],
  }),
  component: Landing,
});

function Landing() {
  useLandingMotion();
  return (
    <main id="main">
      <Hero />
      <AppStrip />
      <Showcase />
      <StepsBand />
      <Bento />
      <MeasuredBand />
      <PrivacyBand />
      <CompareTable />
      <FaqSection />
      <GetBand />
    </main>
  );
}
