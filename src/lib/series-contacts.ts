import { invoke } from '@tauri-apps/api/core';
import { projectMatch } from './project-match';
import type { Evidence } from './series-api';

export interface ContactLink {
  name: string;
  alias: string;
  organization: boolean;
}
export interface Directory {
  revision: string;
  proof: string | null;
  links: ContactLink[];
  items: Evidence['items'];
}
type Edit = {kind:'match'; link:ContactLink; proof:string|null} | {kind:'remove'; index:number; revision:string};

export const contacts = (seriesId:string, edit:Edit|null=null) =>
  invoke<Directory>('series_contacts', {seriesId, edit});

export function mentions(items: Directory['items'], link: ContactLink) {
  return items.filter(item => projectMatch(item.text, {alias:link.alias}) || projectMatch(item.text, {name:link.name}));
}
