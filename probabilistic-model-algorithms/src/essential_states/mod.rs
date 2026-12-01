mod union_find;

use probabilistic_models::StateIndex;
use probabilistic_models::traits::ReadStateSpace;
use typed_index_collections::To1;
use union_find::UnionFind;

pub fn essential_states<M: ReadStateSpace, G: IntoIterator<Item = StateIndex<M::Ix>>>(
    model: &M,
    fixed_groups: impl IntoIterator<Item = G>,
) -> UnionFind<M::Ix> {
    let mut uf = UnionFind::new(model.states());
    let mut fixed = To1::with_entries(vec![false; model.states().len()]);
    for group in fixed_groups {
        uf.merge_all(group.into_iter().inspect(|&s| fixed[s] = true));
    }

    let mut changed = true;
    while changed {
        changed = false;
        for state in model.states() {
            if fixed[state] || uf.find(state) != state {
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
