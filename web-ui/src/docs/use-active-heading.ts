import { useEffect, useState } from 'react';

/** Track the section heading nearest the top of the viewport for "On this page". */
export function useActiveHeading(ids: string[]): string | undefined {
  const [active, setActive] = useState<string>();
  const key = ids.join(' ');

  useEffect(() => {
    if (typeof IntersectionObserver === 'undefined') return;

    const headings = key.split(' ').map((id) => document.getElementById(id)).filter((heading) => heading !== null);
    const visible = new Set<string>();

    const observer = new IntersectionObserver((entries) => {
      for (const entry of entries) {
        if (entry.isIntersecting) visible.add(entry.target.id);
        else visible.delete(entry.target.id);
      }

      const first = headings.find((heading) => visible.has(heading.id));
      if (first) setActive(first.id);
      else setActive(lastAbove(headings));
    }, { rootMargin: '-80px 0px -60% 0px' });

    for (const heading of headings) observer.observe(heading);

    return () => observer.disconnect();
  }, [key]);

  return active;
}

function lastAbove(headings: HTMLElement[]): string | undefined {
  const above = headings.filter((heading) => heading.getBoundingClientRect().top < 80);

  return above.at(-1)?.id;
}
