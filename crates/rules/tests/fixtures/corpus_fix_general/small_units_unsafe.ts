// lib/storage/provider.ts
export interface StorageProvider {
  upload(file: File): Promise<string>;
  createBucket(name: string): Promise<void>;
  setLifecycle(days: number): Promise<void>;
}

export class LocalDisk implements StorageProvider {
  async upload(file: File) {
    return writeToDisk(file);
  }
  async createBucket() {
    throw new Error("not implemented");
  }
  async setLifecycle() {
    throw new Error("not implemented");
  }
}

export class ImageCdn implements StorageProvider {
  async upload(file: File) {
    return cdn.push(file);
  }
  async createBucket() {
    throw new Error("not implemented");
  }
  async setLifecycle() {
    throw new Error("not implemented");
  }
}
