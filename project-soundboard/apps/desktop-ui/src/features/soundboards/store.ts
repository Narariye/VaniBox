import { create } from "zustand";
import { api, errorMessage } from "../../lib/api";
import type { Board } from "../../types";

// Store hanya untuk state UI; state audio tetap di backend (blueprint §10).
interface BoardsState {
  boards: Board[];
  error: string | null;
  load: () => Promise<void>;
  add: (name: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
}

export const useBoards = create<BoardsState>((set, get) => ({
  boards: [],
  error: null,
  load: async () => {
    try {
      set({ boards: await api.boards.list(), error: null });
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },
  add: async (name) => {
    try {
      await api.boards.create(name);
      await get().load();
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },
  remove: async (id) => {
    try {
      await api.boards.delete(id);
      await get().load();
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },
}));
