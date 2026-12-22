import {
  exportFile as exportFileCommand,
  openSourceFile as openSourceFileCommand,
  pickFile as pickFileCommand,
  pickFiles as pickFilesCommand,
  pickFolder as pickFolderCommand,
  pickSourceFile as pickSourceFileCommand,
  registerFile as registerFileCommand,
  sharedFiles as sharedFilesCommand,
  storageAvailable as storageAvailableCommand,
} from "../../../api/engine";
import type { RegisteredFileView, RegisteredFolderView } from "../../../bindings";

export interface FileCommands {
  pickFile: (title: string | null) => Promise<RegisteredFileView | null>;
  registerFile: (path: string) => Promise<RegisteredFileView>;
  pickFiles: (title: string | null) => Promise<RegisteredFileView[]>;
  pickFolder: (title: string | null) => Promise<RegisteredFolderView | null>;
  pickSourceFile: () => Promise<RegisteredFileView | null>;
  exportFile: (path: string, name: string, mime: string) => Promise<string>;
  storageAvailable: () => Promise<number>;
  sharedFiles: () => Promise<{ uris: string[]; device: string | null }>;
  openSourceFile: (uri: string) => Promise<RegisteredFileView | null>;
}

/** The pickers and file registration: no state, just the bridge. */
export function createFileCommands(): FileCommands {
  return {
    pickFile: (title) => pickFileCommand(title),
    registerFile: (path) => registerFileCommand(path),
    pickFiles: (title) => pickFilesCommand(title),
    pickFolder: (title) => pickFolderCommand(title),
    pickSourceFile: () => pickSourceFileCommand(),
    exportFile: (path, name, mime) => exportFileCommand(path, name, mime),
    storageAvailable: () => storageAvailableCommand(),
    sharedFiles: () => sharedFilesCommand(),
    openSourceFile: (uri) => openSourceFileCommand(uri),
  };
}
