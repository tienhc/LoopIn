export const LOCAL_IMAGE_URL_PATTERN =
  /^loopin-image:([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.(?:png|jpg|webp|gif))$/;

export interface LocalImageRef {
  raw: string;
  alt: string;
  markdownUrl: string;
  fileName: string;
}

const imageUrlCache = new Map<string, string>();

export function registerWebImageUrl(fileName: string, blob: Blob): string {
  const existing = imageUrlCache.get(fileName);
  if (existing) return existing;
  const url = URL.createObjectURL(blob);
  imageUrlCache.set(fileName, url);
  return url;
}

export function getWebImageUrl(fileName: string): string | null {
  return imageUrlCache.get(fileName) ?? null;
}

export function revokeWebImageUrl(fileName: string): void {
  const existing = imageUrlCache.get(fileName);
  if (existing) {
    URL.revokeObjectURL(existing);
    imageUrlCache.delete(fileName);
  }
}

export function resolveLocalImageSrc(url: string | undefined, _imagesDir: string | undefined): string | null {
  if (!url) return null;
  const match = LOCAL_IMAGE_URL_PATTERN.exec(url);
  if (!match) return null;
  return imageUrlCache.get(match[1]) ?? null;
}

export function extractLocalImages(markdown: string): LocalImageRef[] {
  const items: LocalImageRef[] = [];
  const pattern = /!\[([^\]]*)\]\((loopin-image:([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.(?:png|jpg|webp|gif)))\)/g;
  for (const match of markdown.matchAll(pattern)) {
    items.push({ raw: match[0], alt: match[1], markdownUrl: match[2], fileName: match[3] });
  }
  return items;
}
