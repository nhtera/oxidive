// SPDX-License-Identifier: Apache-2.0

import { Link } from "@tanstack/react-router";
import { strings } from "@/content/strings";

/** The app icon (the teal O with the amber pointer) and the name. Links home. */
export function Brand() {
  return (
    <Link className="brand" to="/" aria-label={strings.nav.home}>
      <img className="brand-mark" src="/favicon.svg" alt="" width={28} height={28} />
      {strings.site.name}
    </Link>
  );
}
