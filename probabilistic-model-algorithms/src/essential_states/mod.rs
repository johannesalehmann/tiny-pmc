mod union_find;

use crate::state_description::StateDescription;
use probabilistic_models::StateIndex;
use probabilistic_models::traits::{ReadAtomicPropositions, ReadStateSpace};
use typed_index_collections::To1;
use union_find::UnionFind;

pub fn essential_states<M: ReadStateSpace + ReadAtomicPropositions>(
    model: &M,
    goal: &StateDescription<M>,
    s0_max: &To1<StateIndex<M::Ix>, bool>,
) -> UnionFind<M::Ix> {
    let mut uf = UnionFind::new(model.states());
    uf.merge_all(model.states().into_iter().filter(|&s| goal.is_set(s)));
    uf.merge_all(s0_max.true_values());

    let mut changed = true;
    while changed {
        changed = false;
        for state in model.states() {
            if goal.is_set(state) || s0_max[state] || uf.find(state) != state {
                continue;
            }
            if let Some(dominator) = unique_successor_class(model, &mut uf, state) {
                uf.union(state, dominator);
                changed = true;
            }
        }
    }
    uf
}

fn unique_successor_class<M: ReadStateSpace>(
    model: &M,
    uf: &mut UnionFind<M::Ix>,
    state: StateIndex<M::Ix>,
) -> Option<StateIndex<M::Ix>> {
    let mut classes = model.successors_of_state(state).map(|s| uf.find(s));
    let first = classes.next()?;
    (first != state && classes.all(|c| c == first)).then_some(first)
}
