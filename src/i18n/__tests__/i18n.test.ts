import { expect, it } from "vitest";
import { en } from "../en";
import { ja } from "../ja";
import { vi } from "../vi";
import { templateIds, templates } from "../templates";

function entries(value: object, prefix = ""): [string, unknown][] {
  return Object.entries(value).flatMap(([key, child]) => {
    const path = prefix ? `${prefix}.${key}` : key;
    return child && typeof child === "object" && Object.keys(child).length > 0
      ? entries(child, path)
      : [[path, child]];
  });
}

const locales = { vi, en, ja };
const english = new Map(entries(en));
const keys = [...english.keys()].sort();
const templateKeys = ["clientMeeting", "dailyStandup", "oneOnOne", "projectReview"];
const parameters = (text: string) => text.match(/\{[a-z][a-z0-9]*\}/gi)?.sort() ?? [];

function expectTranslation(value: unknown, path: string) {
  expect(typeof value, path).toBe("string");
  expect((value as string).trim(), path).not.toBe("");
  expect(value, path).not.toMatch(/\b(?:TODO|FIXME)\b/i);
}

it.each(["vi", "en", "ja"] as const)("%s has exactly the shared keys and complete values", (locale) => {
  const actual = entries(locales[locale]);
  expect(actual.map(([key]) => key).sort()).toEqual(keys);
  for (const [key, value] of actual) {
    const path = `${locale}.${key}`;
    expectTranslation(value, path);
    expect(parameters(value as string), path).toEqual(parameters(english.get(key) as string));
  }
});

it.each(["vi", "en", "ja"] as const)("%s contains all four meeting templates", (locale) => {
  expect([...templateIds].sort()).toEqual(templateKeys);
  expect(Object.keys(templates[locale]).sort()).toEqual(templateKeys);
  for (const id of templateIds) {
    expectTranslation(locales[locale].templates[id], `${locale}.templates.${id}`);
    expectTranslation(templates[locale][id], `${locale}.${id}`);
  }
});
