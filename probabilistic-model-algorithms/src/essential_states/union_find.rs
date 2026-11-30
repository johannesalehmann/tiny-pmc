use probabilistic_models::{Ix, StateIndex};
use typed_index_collections::{SemiboundedIndexRange, To1};

pub struct UnionFind<I: Ix> {
    parent: To1<StateIndex<I>, StateIndex<I>>,
}

impl<I: Ix> UnionFind<I> {
    pub fn new(states: SemiboundedIndexRange<StateIndex<I>>) -> Self {
        Self {
            parent: To1::with_entries(states.into_iter().collect::<Vec<_>>()),
        }
    }

    pub fn find(&mut self, state: StateIndex<I>) -> StateIndex<I> {
        let mut root = state;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = state;
        while current != root {
            current = std::mem::replace(&mut self.parent[current], root);
        }
        root
    }

    pub fn union(&mut self, dominated: StateIndex<I>, dominator: StateIndex<I>) {
        let dominated_root = self.find(dominated);
        self.parent[dominated_root] = self.find(dominator);
    }

    pub fn merge_all(&mut self, states: impl IntoIterator<Item = StateIndex<I>>) {
        let mut states = states.into_iter();
        if let Some(first) = states.next() {
            for state in states {
                self.union(state, first);
            }
        }
    }
}
