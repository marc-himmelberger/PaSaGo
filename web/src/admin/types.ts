// Shapes of the admin API (crates/server/src/admin*). Only what the pages read.
export type Version = { id: number; number: number; piece_count: number };
export type Municipality = { id: number; osm_relation_id: number; name: string; versions: Version[] };

export type Layout = {
  id: number;
  name: string;
  version: { id: number; number: number };
  areas: { id: number; name: string; piece_count: number }[];
};

/** A piece of a layout export without counterpart on newer street data (glossary: Changed Piece). */
export type ChangedPiece = {
  way: number;
  index: number;
  street: string | null;
  length_m: number | null;
  areas: string[];
  marking: string | null;
  geometry: [number, number][];
};
export type Review = { name: string; from_version: number; to_version: number; changed: ChangedPiece[] };

export type Collection = {
  id: number;
  municipality_id: number;
  municipality: string;
  layout_name: string;
  day: string;
  token: string;
  join_path: string;
  collection_point: [number, number];
  participant_count: number;
  closed: boolean;
  closes_at: number | null;
  closing_set_by_admin: boolean;
  is_today: boolean;
};

export const joinUrl = (c: Pick<Collection, "join_path">) => `${location.origin}${c.join_path}`;
