import type { UpdaterService } from "../../src/services/updaterService";

export function isUpdaterSupported(): boolean {
  return false;
}

export const updaterService: UpdaterService = {
  isSupported: () => false,
  async getVersion() {
    return "";
  },
  async check() {
    return null;
  },
  async relaunch() {},
};
