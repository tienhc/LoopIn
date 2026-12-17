import { convertFileSrc, isTauri } from "@tauri-apps/api/core";

export const LOCAL_IMAGE_URL_PATTERN =
  /^loopin-image:([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.(?:png|jpg|webp|gif))$/;

export interface LocalImageRef {
  raw: string;
  alt: string;
  markdownUrl: string;
  fileName: string;
}

export function resolveLocalImageSrc(url: string | undefined, imagesDir: string | undefined): string | null {
  if (!url || !imagesDir) return null;
  const match = LOCAL_IMAGE_URL_PATTERN.exec(url);
  if (!match) return null;
  const separator = imagesDir.endsWith("\\") || imagesDir.endsWith("/") ? "" : "/";
  const fullPath = `${imagesDir}${separator}${match[1]}`;
  return isTauri() ? convertFileSrc(fullPath) : `http://asset.localhost/${encodeURIComponent(fullPath)}`;
}

export function extractLocalImages(markdown: string): LocalImageRef[] {
  const items: LocalImageRef[] = [];
  const pattern = /!\[([^\]]*)\]\((loopin-image:([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.(?:png|jpg|webp|gif)))\)/g;
  for (const match of markdown.matchAll(pattern)) {
    items.push({ raw: match[0], alt: match[1], markdownUrl: match[2], fileName: match[3] });
  }
  return items;
}
