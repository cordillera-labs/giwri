import type { RitualDefinitionNode } from "./host/bridge";

export type RitualLayoutNode = RitualDefinitionNode & { x: number; y: number };

export type RitualRankColumn = {
  rank: number;
  x: number;
};

export type RitualGraphLayout = {
  width: number;
  height: number;
  nodes: RitualLayoutNode[];
  rankColumns: RitualRankColumn[];
};

const MIN_WIDTH = 960;
const MIN_HEIGHT = 560;
const HORIZONTAL_PADDING = 120;
const VERTICAL_PADDING = 96;
const MIN_RANK_SPACING = 180;
const MIN_PEER_SPACING = 96;

export function layoutRitualDefinition(
  source: RitualDefinitionNode[],
): RitualGraphLayout {
  if (source.length === 0) {
    return { width: MIN_WIDTH, height: MIN_HEIGHT, nodes: [], rankColumns: [] };
  }

  const ranks = [...new Set(source.map((node) => node.rank))].sort(
    (a, b) => a - b,
  );
  const byRank = new Map<number, RitualDefinitionNode[]>();
  for (const rank of ranks) {
    byRank.set(
      rank,
      source.filter((node) => node.rank === rank),
    );
  }

  const maxPeers = Math.max(
    ...[...byRank.values()].map((peers) => peers.length),
  );
  const width = Math.max(
    MIN_WIDTH,
    HORIZONTAL_PADDING * 2 + Math.max(0, ranks.length - 1) * MIN_RANK_SPACING,
  );
  const height = Math.max(
    MIN_HEIGHT,
    VERTICAL_PADDING * 2 + Math.max(0, maxPeers - 1) * MIN_PEER_SPACING,
  );

  const rankColumns = ranks.map((rank, index) => ({
    rank,
    x:
      ranks.length === 1
        ? width / 2
        : HORIZONTAL_PADDING +
          index * ((width - HORIZONTAL_PADDING * 2) / (ranks.length - 1)),
  }));

  const nodes: RitualLayoutNode[] = [];
  for (const column of rankColumns) {
    const peers = byRank.get(column.rank) ?? [];
    const occupiedHeight = Math.max(0, peers.length - 1) * MIN_PEER_SPACING;
    const firstY = (height - occupiedHeight) / 2;

    peers.forEach((node, peerIndex) => {
      nodes.push({
        ...node,
        x: column.x,
        y: firstY + peerIndex * MIN_PEER_SPACING,
      });
    });
  }

  return { width, height, nodes, rankColumns };
}
