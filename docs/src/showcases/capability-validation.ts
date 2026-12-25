/**
 * A merged showcase must redirect to a registered showcase, and must not be
 * registered itself: the old address would then never redirect. A target
 * with a fragment must name one of that showcase's tabs.
 */
export function collectMovedShowcaseIssues(
  moved: Readonly<Record<string, string>>,
  owners: readonly { href: string; tabs: readonly string[] }[],
): string[] {
  const issues: string[] = [];
  for (const [from, to] of Object.entries(moved)) {
    if (owners.some((owner) => owner.href === from)) {
      issues.push(`moved showcase ${from} is still a registered showcase`);
    }
    const [href, tab] = to.split("#");
    const target = owners.find((owner) => owner.href === href);
    if (target === undefined) {
      issues.push(`moved showcase ${from} redirects to an unknown showcase ${to}`);
    } else if (tab !== undefined && !target.tabs.includes(tab)) {
      issues.push(`moved showcase ${from} redirects to a tab ${target.href} does not have: ${tab}`);
    }
  }
  return issues;
}
