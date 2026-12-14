// Navigation of the Platform Admin pages: hash routes below `#admin`. Presentation only.
//   #admin                                  Gemeinden
//   #admin/gemeinde/<id>                    one Gemeinde: Strassendaten, Gebietsaufteilungen, Sammlungen
//   #admin/gemeinde/<id>/aufteilung/<id>    editor of a Gebietsaufteilung
//   #admin/gemeinde/<id>/sammlung-neu       create a Sammlung
//   #admin/sammlung/<id>                    overview of a Sammlung
//   #admin/diagnose                         GPS-Diagnose
export type Route =
  | { page: "municipalities" }
  | { page: "municipality"; id: number }
  | { page: "layout"; municipalityId: number; layoutId: number }
  | { page: "new-collection"; municipalityId: number }
  | { page: "collection"; id: number }
  | { page: "diagnostics" };

const id = (v: string | undefined) => (v !== undefined && /^\d+$/.test(v) ? Number(v) : null);

export function parse(hash: string): Route {
  const [, a, b, c, d] = hash.replace(/^#/, "").split("/");
  const first = id(b);
  if (a === "gemeinde" && first !== null) {
    const second = id(d);
    if (c === "aufteilung" && second !== null) return { page: "layout", municipalityId: first, layoutId: second };
    if (c === "sammlung-neu") return { page: "new-collection", municipalityId: first };
    return { page: "municipality", id: first };
  }
  if (a === "sammlung" && first !== null) return { page: "collection", id: first };
  if (a === "diagnose") return { page: "diagnostics" };
  return { page: "municipalities" };
}

class Router {
  current = $state<Route>(parse(location.hash));

  constructor() {
    addEventListener("hashchange", () => (this.current = parse(location.hash)));
  }
}

export const router = new Router();

export const paths = {
  home: "#admin",
  municipality: (id: number) => `#admin/gemeinde/${id}`,
  layout: (municipalityId: number, layoutId: number) => `#admin/gemeinde/${municipalityId}/aufteilung/${layoutId}`,
  newCollection: (municipalityId: number) => `#admin/gemeinde/${municipalityId}/sammlung-neu`,
  collection: (id: number) => `#admin/sammlung/${id}`,
  diagnostics: "#admin/diagnose",
};

export function go(hash: string) {
  location.hash = hash;
}
