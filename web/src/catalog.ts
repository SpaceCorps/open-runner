/**
 * The known repositories and how the projects take them in: one by one, or with all of their organization. The rules are
 * those of projects.ts.
 */
import { ruled, type Project } from "./projects.ts";

export const ownerOf = (repository: string) => repository.split("/")[0]!;

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const byName = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base" });

/** Every organization that has a known repository or is in a project, once however it is written. */
export function owners(repositories: string[], projects: Project[]): string[] {
  const found = new Map<string, string>();
  for (const owner of [...repositories.map(ownerOf), ...projects.flatMap((p) => p.organizations)]) {
    const key = owner.toLowerCase();
    if (!found.has(key)) found.set(key, owner);
  }
  return [...found.values()].sort(byName);
}

export interface Membership {
  /** The project the repository was given to itself, "" for none. */
  explicit: string;
  /** The project of its organization, "" for none: where it is without a rule of its own. */
  inherited: string;
}

export const membership = (projects: Project[], repository: string): Membership => ({
  explicit: ruled(projects, "repositories", repository),
  inherited: ruled(projects, "organizations", ownerOf(repository)),
});

/** The known repositories of a project: those its organizations bring, and those given to it one by one. */
export function members(project: Project, repositories: string[], projects: Project[]) {
  const byOrganization: string[] = [];
  for (const repository of repositories) {
    const { explicit, inherited } = membership(projects, repository);
    if (!explicit && inherited === project.name) byOrganization.push(repository);
  }
  return { byOrganization, explicit: [...project.repositories].sort(byName) };
}

/** Those of the organization, "" for any, whose name has every word of the search. */
export function search(repositories: string[], words: string, owner: string): string[] {
  const wanted = words.toLowerCase().split(/\s+/).filter(Boolean);
  return repositories.filter(
    (r) =>
      (!owner || same(ownerOf(r), owner)) && wanted.every((word) => r.toLowerCase().includes(word)),
  );
}
