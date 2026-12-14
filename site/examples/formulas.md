# Contest Notes

## Dynamic Programming

$$dp_{i,j} = \min(dp_{i-1,j}, dp_{i,j-1}) + a_{i,j}$$

Complexity: $O(nm)$ time and $O(m)$ space.

---

## Graph Shortest Path

Dijkstra's algorithm runs in $O((V + E) \log V)$ with a binary heap.
