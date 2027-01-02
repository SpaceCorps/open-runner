import { describe, expect, test } from "vite-plus/test";

import { members, membership, owners, search } from "./catalog.ts";
import { assign, type Project } from "./projects.ts";

const project = (name: string, more: Partial<Project> = {}): Project => ({
  name,
  organizations: [],
  repositories: [],
  folders: [],
  ...more,
});
const repositories = ["acme/app", "acme/shop", "Globex/api", "initech/site"];
const projects = [
  project("Web", { organizations: ["Acme"] }),
  project("Data", { repositories: ["ACME/Shop", "globex/api"] }),
];

describe("the known repositories", () => {
  test("their organizations, with those that only a project names", () => {
    const more = [...projects, project("Later", { organizations: ["hooli", "globex"] })];
    expect(owners(repositories, more)).toEqual(["acme", "Globex", "hooli", "initech"]);
  });

  test("an explicit project goes before that of the organization", () => {
    expect(membership(projects, "acme/shop")).toEqual({ explicit: "Data", inherited: "Web" });
    expect(membership(projects, "acme/app")).toEqual({ explicit: "", inherited: "Web" });
    expect(membership(projects, "initech/site")).toEqual({ explicit: "", inherited: "" });
  });

  test("without its own rule a repository goes back to its organization's project", () => {
    const back = assign(projects, "repositories", "acme/shop", "");
    expect(membership(back, "acme/shop")).toEqual({ explicit: "", inherited: "Web" });
  });

  test("what a project has, by organization and one by one", () => {
    expect(members(projects[0]!, repositories, projects)).toEqual({
      byOrganization: ["acme/app"],
      explicit: [],
    });
    expect(members(projects[1]!, repositories, projects)).toEqual({
      byOrganization: [],
      explicit: ["ACME/Shop", "globex/api"],
    });
  });

  test("searching by words and by organization", () => {
    expect(search(repositories, "", "")).toEqual(repositories);
    expect(search(repositories, " AP ac ", "")).toEqual(["acme/app"]);
    expect(search(repositories, "a", "globex")).toEqual(["Globex/api"]);
    expect(search(repositories, "nothing", "")).toEqual([]);
  });
});
