//! A flowchart laid out in layers, as Mermaid's own renderer (dagre) lays one out: ranks along the
//! flow, nodes ordered within their rank to cross few arrows and lined up with the nodes they link
//! to, and room between ranks for the arrows' labels. An arrow leaves the side of its node, bends
//! once, and carries its label on a straight stretch; an arrow back against the flow goes round
//! below (or beside) the nodes it passes, inside the group both its ends are in (whose frame makes
//! room for it) rather than below the other groups; an arrow to its own node loops out of its side, its
//! label on the loop's far stretch as other labels sit on their arrows, and an arrow going back
//! into (or out of) that side keeps clear of the loop.
//!
//! Subgroups (`subgraph … end`, nested too) are laid out with the rest: the whole flowchart takes
//! ranks together, a group in as few as it can (a node of it nothing leads to comes no later than
//! the rest), a group's members stay side by side in each rank, with room where a rank passes into
//! or out of a group (and for its title), and whatever isn't a group's is moved out of its frame,
//! which then holds just its members. Nodes with no arrows to order them by keep the order they were
//! written in, and a band across the drawing left empty by lining up closes.
//!
//! Groups side by side keep one order in every rank, the one with the fewest arrows between groups
//! far apart (then the order written), and a long arrow from one group to another passes between
//! the two. Lining up then moves the nodes and the frames' sides together, each frame the same
//! across every rank it crosses and as narrow as what it holds, the rest kept outside
//! (`separation` solves it): each arrow pulls its ends into line, more where it runs on through
//! stand-ins and less where it leaves a group, so a chain inside a group runs straight and the
//! arrows out of it bend in the gaps between frames.
//!
//! An arrow bends clear of the frames of groups it doesn't join and of the nodes beside its ends,
//! and a label another arrow runs through moves along its own arrow, out of the way; an arrow's
//! bend keeps clear of the labels of the others. An arrow
//! crossing ranks runs on straight past what is in them, bending only to get round a node, a frame
//! or a label in its way, as few times as it can. Labels wider than their nodes keep the nodes of a
//! rank apart, as Mermaid's labels take room as nodes do, and an arrow into a node under another's
//! label comes down beside the label.
//!
//! Between two ranks where no arrow carries a label, the arrows turn on tracks ([`channels`]): those
//! coming into one point (or leaving one) share a line across, lines that would meet keep a track
//! apart, in the order that has the fewest arrows crossing, clear of the nodes and past the frames
//! of the groups the arrows leave (before those they come into); the gap widens to hold them.
//!
//! An arrow from or to a group (`daily ==> monthly`) is laid out as one from its last node or to its
//! first, and drawn from or to the group's frame.
//!
//! mermaid-rs-renderer measures the nodes and labels and draws the result: only the positions are
//! this module's. A flowchart it can't lay out this way (groups that overlap without one holding
//! the other, a label at an arrow's end, an arrow between a group and what is in it) keeps the
//! renderer's own layout.

use std::collections::HashMap;

use mermaid_rs_renderer::{Direction, Graph, Layout, NodeShape};

use super::separation;

/// The space round the drawing.
const MARGIN: f32 = 8.0;
/// Between two nodes of a rank.
const NODE_GAP: f32 = 34.0;
/// Between a node and an arrow passing it in its rank, or two such arrows.
const PASS_GAP: f32 = 12.0;
/// Between two ranks, at least (Mermaid's `rankSpacing`).
const RANK_GAP: f32 = 50.0;
/// The arrow left showing on each side of a label on it.
const LABEL_MARGIN: f32 = 16.0;
/// How far from a node an arrow bends.
const JOG: f32 = 18.0;
/// How much further each next arrow of a node bends, so arrows meeting at a node don't overlap.
const STAGGER: f32 = 8.0;
/// The most arrows of a node staggered; the rest bend with the last.
const STAGGER_MAX: usize = 4;
/// Below the nodes, between the lanes of arrows going back.
const LANE_GAP: f32 = 24.0;
/// The most nodes laid out this way.
const MAX_NODES: usize = 200;
/// Passes of ordering and of lining up.
const ORDER_PASSES: usize = 8;
const ALIGN_PASSES: usize = 12;
/// Inside a group's frame, round its members.
const GROUP_PAD: f32 = 16.0;
/// A group's title: the renderer draws it 12 below the frame's top; this much more below it.
const TITLE_BELOW: f32 = 16.0;
/// Between two ranks with a group's frame between them and no label, outside the frames.
const FRAME_GAP: f32 = 28.0;
/// How far an arrow to its own node goes out of the node, and how far apart it leaves and comes back.
const LOOP_OUT: f32 = 22.0;
const LOOP_HALF: f32 = 20.0;
/// What a bend of an arrow crossing ranks costs it, against how far across the flow it goes: it
/// takes a longer way round rather than bend once more.
const BEND_COST: f32 = 1000.0;
/// Between a node and the label of its arrow to itself, which sits on the loop's far stretch.
const LOOP_LABEL_GAP: f32 = 8.0;
/// Between an arrow to its own node and another arrow going into or out of the same side.
const LOOP_CLEAR: f32 = 8.0;
/// Round a label, kept clear of other arrows.
const LABEL_CLEAR: f32 = 3.0;
/// Across the flow between the labels of arrows side by side, or a label and a neighbour's box.
const LABEL_GAP: f32 = 12.0;
/// How much an arrow leaving a group pulls, against one inside it ([`pull`]).
const LEAVING_PULL: f32 = 0.2;
/// The most passes lining up inside frames takes.
const FRAME_PASSES: usize = 200;
/// And the most work: passes times the values and constraints each solves (a large drawing takes
/// fewer passes).
const FRAME_WORK: usize = 60_000;
/// Lining up inside frames has settled once all items move alike within this.
const SETTLED: f32 = 0.5;
/// Closer than this an arrow counts as straight, in lining up inside frames.
const STRAIGHT: f32 = 2.0;
/// Along the flow between the turns of arrows sharing the gap between two ranks ([`channels`]), and
/// between such a turn and a frame or a node it passes.
const TRACK_GAP: f32 = 14.0;
const TRACK_CLEAR: f32 = 16.0;
/// How much the square of an arrow's stretch across counts, against the stretch itself.
const SQUARE_PULL: f32 = 0.0002;

/// A point or a size along the flow (`main`) and across it (`cross`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct At {
    main: f32,
    cross: f32,
}

fn at(main: f32, cross: f32) -> At {
    At { main, cross }
}

/// A node of the layered graph: a flowchart node, or a stand-in where an arrow crosses a rank.
#[derive(Clone, Debug)]
struct Item {
    size: At,
    rank: usize,
    /// Its centre's place across the flow.
    cross: f32,
    /// Ports can spread along its side (a box); other shapes take their arrows at the middle.
    spreads: bool,
    stand_in: bool,
    /// A place kept for a group in a rank none of its own is in ([`add_skeletons`]): it keeps the
    /// group's place across the flow there while the ranks are ordered and lined up, then goes.
    skeleton: bool,
    /// The groups it is in, outermost first.
    groups: Vec<usize>,
    /// Room kept after it across the flow (for an arrow looping out of it and its label, and the
    /// lanes of arrows going back inside its group), and of that the lanes'.
    room: f32,
    lane_room: f32,
    /// How far either side of its middle across the flow the labels of the arrows over it (`[0]`,
    /// coming in) and under it (`[1]`, going out) reach, if any sit there ([`label_reach`]).
    reach: [f32; 2],
}

/// An arrow: the items it goes through in rank order (two for neighbouring ranks), its label's
/// size and the stand-in carrying it (else it is on the first stretch), whether it goes back
/// against the flow, and whether it goes to its own node.
#[derive(Clone, Debug)]
struct Arrow {
    path: Vec<usize>,
    label: Option<At>,
    label_at: Option<usize>,
    back: bool,
    looped: bool,
    /// The groups it leaves and enters by their frames (an arrow from or to a group), cut there.
    cut: [Option<usize>; 2],
    /// Going back, the group it goes round inside, below the group's own items.
    lane: Option<usize>,
}

/// A group of nodes: its members (items), the group holding it, its title's size (x by y) and
/// its frame once placed (main and cross, low and high).
#[derive(Clone, Debug)]
struct Group {
    members: Vec<usize>,
    parent: Option<usize>,
    title: (f32, f32),
    frame: [f32; 4],
}

/// Which side of a group's frame its title takes, by the flowchart's direction: the title is drawn
/// at the frame's top on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TitleSide {
    MainLow,
    MainHigh,
    CrossLow,
}

/// The layered graph being laid out.
struct Layers {
    items: Vec<Item>,
    arrows: Vec<Arrow>,
    ranks: Vec<Vec<usize>>,
    groups: Vec<Group>,
    title_side: TitleSide,
}

/// Lays out `layout` (the renderer's, for `graph`) in layers. `false` leaves it as it was.
pub(super) fn relayout(graph: &Graph, layout: &mut Layout) -> bool {
    let Some(ids) = node_ids(graph, layout) else { return false };
    let horizontal = matches!(graph.direction, Direction::LeftRight | Direction::RightLeft);
    let Some(mut layers) = build(graph, layout, &ids, horizontal) else { return false };
    label_reach(&mut layers);
    order(&mut layers);
    reserve_lanes(&mut layers);
    line_up(&mut layers);
    drop_skeletons(&mut layers);
    close_gaps(&mut layers);
    clear_labels(&mut layers);
    let mut mains = rank_mains(&layers);
    clear_groups(&mut layers, &mains);
    straighten(&mut layers, &mains);
    let tracks = channels(&mut layers, &mut mains);
    // Routed twice: the second time each arrow's turns keep clear of the labels the first put.
    let route_all = |labels: &[(usize, [f32; 4])]| {
        let mut routes = Vec::with_capacity(layers.arrows.len());
        let mut lanes = 0;
        for (i, arrow) in layers.arrows.iter().enumerate() {
            let mut route = route(&layers, &mains, i, &mut lanes, labels, &tracks);
            cut(&mut route, &layers, arrow.cut);
            routes.push(route);
        }
        routes
    };
    let first = route_all(&[]);
    let labels = label_boxes(&layers, &first);
    let mut routes = if labels.is_empty() { first } else { route_all(&labels) };
    slide_labels(&layers, &mut routes);
    write(layout, &ids, &layers, &mains, &routes, graph.direction);
    true
}

/// The flowchart's node ids in the order they were written, when this layout can take the graph.
fn node_ids(graph: &Graph, layout: &Layout) -> Option<Vec<String>> {
    let simple = graph.nodes.len() <= MAX_NODES
        && layout.edges.len() == graph.edges.len()
        && graph
            .edges
            .iter()
            .zip(&layout.edges)
            .all(|(e, l)| e.from == l.from && e.to == l.to && e.start_label.is_none() && e.end_label.is_none())
        // Nothing hidden but a group's stand-in, for an arrow to the group.
        && layout.nodes.iter().all(|(id, n)| match n.anchor_subgraph {
            Some(_) => graph.subgraphs.iter().any(|s| s.id.as_deref() == Some(id.as_str())),
            None => !n.hidden,
        })
        && graph.nodes.keys().all(|id| layout.nodes.contains_key(id))
        && graph.subgraphs.iter().all(|s| !s.nodes.is_empty() && s.nodes.iter().all(|n| graph.nodes.contains_key(n)));
    if !simple {
        return None;
    }
    // Groups either hold one another or have no node in common.
    for (i, a) in graph.subgraphs.iter().enumerate() {
        for b in graph.subgraphs.iter().skip(i + 1) {
            let shared = a.nodes.iter().filter(|n| b.nodes.contains(n)).count();
            if shared > 0 && shared != a.nodes.len().min(b.nodes.len()) {
                return None;
            }
        }
    }
    // A group's stand-in is the group's frame, not a node.
    let mut ids: Vec<String> = graph.nodes.keys().filter(|id| layout.nodes.get(*id).is_some_and(|n| n.anchor_subgraph.is_none())).cloned().collect();
    ids.sort_by_key(|id| (graph.node_order.get(id).copied().unwrap_or(usize::MAX), id.clone()));
    (!ids.is_empty()).then_some(ids)
}

/// The size of `w` × `h` along and across the flow.
fn oriented(w: f32, h: f32, horizontal: bool) -> At {
    if horizontal { at(w, h) } else { at(h, w) }
}

/// The groups of the flowchart, each with the group holding it (the smallest larger one holding
/// all its nodes), and each node's groups, outermost first.
fn groups(graph: &Graph, layout: &Layout, index: &HashMap<&str, usize>) -> (Vec<Group>, Vec<Vec<usize>>) {
    let sets: Vec<Vec<usize>> = graph.subgraphs.iter().map(|s| s.nodes.iter().filter_map(|n| index.get(n.as_str()).copied()).collect()).collect();
    let mut groups: Vec<Group> = Vec::with_capacity(sets.len());
    for (g, members) in sets.iter().enumerate() {
        let parent = sets
            .iter()
            .enumerate()
            .filter(|(o, other)| *o != g && other.len() > members.len() && members.iter().all(|m| other.contains(m)))
            .min_by_key(|(_, other)| other.len())
            .map(|(o, _)| o);
        let title = layout
            .subgraphs
            .iter()
            .find(|s| s.nodes == graph.subgraphs.get(g).map(|sg| sg.nodes.clone()).unwrap_or_default())
            .filter(|s| !s.label.trim().is_empty())
            .map_or((0.0, 0.0), |s| (s.label_block.width, s.label_block.height));
        groups.push(Group { members: members.clone(), parent, title, frame: [0.0; 4] });
    }
    let mut of_node: Vec<Vec<usize>> = vec![Vec::new(); index.len()];
    for (g, group) in groups.iter().enumerate() {
        for &m in &group.members {
            if let Some(list) = of_node.get_mut(m) {
                list.push(g);
            }
        }
    }
    // Outermost first: a group holding another has more members.
    for list in &mut of_node {
        list.sort_by_key(|g| std::cmp::Reverse(groups.get(*g).map_or(0, |gr| gr.members.len())));
    }
    (groups, of_node)
}

/// The node standing for `group` at an arrow's end: of its nodes, the last no arrow leads from to
/// another of them (`from`, the arrow leaving the group), or the first none leads to.
fn standing_for(group: &Group, plain: &[(usize, usize)], from: bool) -> Option<usize> {
    let members = &group.members;
    let inner = |m: usize| plain.iter().any(|&(a, b)| a != b && if from { a == m && members.contains(&b) } else { b == m && members.contains(&a) });
    if from {
        members.iter().rev().find(|&&m| !inner(m)).or(members.last()).copied()
    } else {
        members.iter().find(|&&m| !inner(m)).or(members.first()).copied()
    }
}

/// The groups two lists of groups share, outermost first.
fn shared(a: &[usize], b: &[usize]) -> Vec<usize> {
    a.iter().zip(b).take_while(|(x, y)| x == y).map(|(x, _)| *x).collect()
}

/// The layered graph: ranks from the arrows (those closing a loop turned round), and stand-ins
/// where an arrow spans several ranks.
fn build(graph: &Graph, layout: &Layout, ids: &[String], horizontal: bool) -> Option<Layers> {
    let index: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    let (groups, of_node) = groups(graph, layout, &index);
    let mut items = Vec::with_capacity(ids.len());
    for (i, id) in ids.iter().enumerate() {
        let n = layout.nodes.get(id)?;
        let spreads = matches!(n.shape, NodeShape::Rectangle | NodeShape::RoundRect | NodeShape::Subroutine);
        let groups = of_node.get(i).cloned().unwrap_or_default();
        items.push(Item {
            size: oriented(n.width, n.height, horizontal),
            rank: 0,
            cross: 0.0,
            spreads,
            stand_in: false,
            skeleton: false,
            groups,
            room: 0.0,
            lane_room: 0.0,
            reach: [0.0; 2],
        });
    }
    // An arrow to or from a group goes from or to a node of the group standing for it, the arrow
    // then cut at the group's frame.
    let group_ids: HashMap<&str, usize> = graph.subgraphs.iter().enumerate().filter_map(|(g, s)| Some((s.id.as_deref()?, g))).collect();
    let plain: Vec<(usize, usize)> = graph.edges.iter().filter_map(|e| Some((*index.get(e.from.as_str())?, *index.get(e.to.as_str())?))).collect();
    let end_of = |id: &str, from: bool| -> Option<(usize, Option<usize>)> {
        if let Some(&i) = index.get(id) {
            return Some((i, None));
        }
        let g = *group_ids.get(id)?;
        Some((standing_for(groups.get(g)?, &plain, from)?, Some(g)))
    };
    let mut pairs = Vec::with_capacity(graph.edges.len());
    let mut cuts = Vec::with_capacity(graph.edges.len());
    for e in &graph.edges {
        let ((from, from_group), (to, to_group)) = (end_of(&e.from, true)?, end_of(&e.to, false)?);
        // Between a group and what is in it there is no arrow from frame to frame.
        let holds = |g: Option<usize>, item: usize| g.and_then(|g| groups.get(g)).is_some_and(|g| g.members.contains(&item));
        if holds(from_group, to) || holds(to_group, from) {
            return None;
        }
        pairs.push((from, to));
        cuts.push([from_group, to_group]);
    }
    // Arrows to their own node take no part in the ranks.
    let ranked: Vec<(usize, usize)> = pairs.iter().copied().filter(|(a, b)| a != b).collect();
    let back_ranked = loops(items.len(), &ranked);
    let mut ranks = ranking(items.len(), &ranked, &back_ranked)?;
    compact_groups(&mut ranks, &ranked, &back_ranked, &of_node, &groups);
    for (item, rank) in items.iter_mut().zip(&ranks) {
        item.rank = *rank;
    }
    let mut back_of = back_ranked.into_iter();
    let mut arrows = Vec::with_capacity(pairs.len());
    for (i, &(from, to)) in pairs.iter().enumerate() {
        let label = layout.edges.get(i).and_then(|e| e.label.as_ref()).map(|t| oriented(t.width, t.height, horizontal));
        if from == to {
            if let Some(item) = items.get_mut(from) {
                item.room = item.room.max(loop_out(label) + label.map_or(0.0, |l| l.cross / 2.0 + LABEL_CLEAR));
            }
            arrows.push(Arrow { path: vec![from, from], label, label_at: None, back: false, looped: true, cut: [None; 2], lane: None });
            continue;
        }
        let backwards = back_of.next().unwrap_or(false);
        let mut path = vec![from];
        let (a, b) = (ranks.get(from).copied().unwrap_or(0), ranks.get(to).copied().unwrap_or(0));
        if !backwards {
            // A stand-in is in the groups both ends are in.
            let groups =
                shared(&items.get(from).map(|i| i.groups.clone()).unwrap_or_default(), &items.get(to).map(|i| i.groups.clone()).unwrap_or_default());
            for rank in a + 1..b {
                items.push(Item {
                    size: at(0.0, 2.0),
                    rank,
                    cross: 0.0,
                    spreads: false,
                    stand_in: true,
                    skeleton: false,
                    groups: groups.clone(),
                    room: 0.0,
                    lane_room: 0.0,
                    reach: [0.0; 2],
                });
                path.push(items.len() - 1);
            }
        }
        path.push(to);
        // An arrow crossing ranks carries its label on its middle stand-in, which takes its size so
        // the ranks keep room for it.
        let mut label_at = None;
        if let Some(size) = label
            && path.len() > 2
            && let Some(&middle) = path.get(path.len() / 2)
            && let Some(item) = items.get_mut(middle)
        {
            item.size = size;
            label_at = Some(middle);
        }
        let cut = cuts.get(i).copied().unwrap_or([None; 2]);
        arrows.push(Arrow { path, label, label_at, back: backwards || b <= a, looped: false, cut, lane: None });
    }
    let count = items.iter().map(|i| i.rank).max().unwrap_or(0) + 1;
    let mut by_rank = vec![Vec::new(); count];
    for (i, item) in items.iter().enumerate() {
        if let Some(rank) = by_rank.get_mut(item.rank) {
            rank.push(i);
        }
    }
    let title_side = match graph.direction {
        Direction::TopDown => TitleSide::MainLow,
        Direction::BottomTop => TitleSide::MainHigh,
        Direction::LeftRight | Direction::RightLeft => TitleSide::CrossLow,
    };
    Some(Layers { items, arrows, ranks: by_rank, groups, title_side })
}

/// The arrows that close a loop, found depth first in the order the nodes were written.
fn loops(n: usize, pairs: &[(usize, usize)]) -> Vec<bool> {
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, &(from, _)) in pairs.iter().enumerate() {
        if let Some(list) = out.get_mut(from) {
            list.push(i);
        }
    }
    let mut back = vec![false; pairs.len()];
    // 0 unseen, 1 on the path being walked, 2 done.
    let mut state = vec![0u8; n];
    for start in 0..n {
        if state.get(start) != Some(&0) {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        if let Some(s) = state.get_mut(start) {
            *s = 1;
        }
        while let Some(&mut (node, ref mut next)) = stack.last_mut() {
            let Some(&edge) = out.get(node).and_then(|l| l.get(*next)) else {
                if let Some(s) = state.get_mut(node) {
                    *s = 2;
                }
                stack.pop();
                continue;
            };
            *next += 1;
            let to = pairs.get(edge).map_or(node, |p| p.1);
            match state.get(to) {
                Some(1) => {
                    if let Some(b) = back.get_mut(edge) {
                        *b = true;
                    }
                }
                Some(0) => {
                    if let Some(s) = state.get_mut(to) {
                        *s = 1;
                    }
                    stack.push((to, 0));
                }
                _ => {}
            }
        }
    }
    back
}

/// Each node's rank: one after its furthest predecessor (arrows closing a loop count turned
/// round), and a node nothing leads to just before the first node it leads to.
fn ranking(n: usize, pairs: &[(usize, usize)], back: &[bool]) -> Option<Vec<usize>> {
    let flow: Vec<(usize, usize)> = pairs.iter().zip(back).map(|(&(a, b), &turned)| if turned { (b, a) } else { (a, b) }).collect();
    let mut into = vec![0usize; n];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(a, b) in &flow {
        *into.get_mut(b)? += 1;
        out.get_mut(a)?.push(b);
    }
    let mut rank = vec![0usize; n];
    let mut ready: Vec<usize> = (0..n).filter(|&i| into.get(i) == Some(&0)).collect();
    let mut sorted = Vec::with_capacity(n);
    while let Some(a) = ready.pop() {
        sorted.push(a);
        let r = rank.get(a).copied().unwrap_or(0);
        for &b in out.get(a)? {
            let rb = rank.get_mut(b)?;
            *rb = (*rb).max(r + 1);
            let left = into.get_mut(b)?;
            *left -= 1;
            if *left == 0 {
                ready.push(b);
            }
        }
    }
    if sorted.len() != n {
        return None;
    }
    let sources: Vec<bool> = (0..n).map(|i| !flow.iter().any(|&(_, b)| b == i)).collect();
    for &a in sorted.iter().rev() {
        let next = out.get(a)?.iter().filter_map(|&b| rank.get(b).copied()).min();
        if sources.get(a) == Some(&true)
            && let Some(next) = next
        {
            *rank.get_mut(a)? = next.saturating_sub(1);
        }
    }
    Some(rank)
}

/// Each group's nodes in as few ranks as they can take, as Mermaid keeps a group together: a node
/// of a group nothing leads to (free to come as early as it likes) comes no later than the last of
/// the group's other nodes, and one leading nowhere at the group's first. A group of such nodes only
/// takes the latest rank all of them can: a node leading on from a group to the next rank no longer
/// leaves the rest of its group a rank behind.
fn compact_groups(rank: &mut [usize], pairs: &[(usize, usize)], back: &[bool], of_node: &[Vec<usize>], groups: &[Group]) {
    let flow: Vec<(usize, usize)> = pairs.iter().zip(back).map(|(&(a, b), &turned)| if turned { (b, a) } else { (a, b) }).collect();
    let free = |i: usize| !flow.iter().any(|&(_, b)| b == i);
    // The rank just before the first node it leads to, if it leads anywhere.
    let before_next = |rank: &[usize], i: usize| {
        flow.iter().filter(|&&(a, _)| a == i).filter_map(|&(_, b)| rank.get(b).copied()).min().map(|r| r.saturating_sub(1))
    };
    for (g, group) in groups.iter().enumerate() {
        // The nodes whose innermost group this is.
        let own: Vec<usize> = group.members.iter().copied().filter(|&m| of_node.get(m).and_then(|l| l.last()) == Some(&g)).collect();
        let fixed: Vec<usize> = group.members.iter().filter(|&&m| !free(m)).filter_map(|&m| rank.get(m).copied()).collect();
        let (first, last) = (fixed.iter().min().copied(), fixed.iter().max().copied());
        let together = own.iter().filter(|&&m| free(m)).filter_map(|&m| before_next(rank, m)).min().unwrap_or(0);
        for &m in own.iter().filter(|&&m| free(m)) {
            let next = before_next(rank, m);
            let place = match (first, last, next) {
                (Some(_), Some(last), Some(next)) => next.min(last),
                (Some(first), _, None) => first,
                _ => together,
            };
            if let Some(r) = rank.get_mut(m) {
                *r = place;
            }
        }
    }
}

/// The items next to `item` in the neighbouring rank (`before` the one before it, else after).
fn neighbours(layers: &Layers, item: usize, before: bool) -> Vec<usize> {
    // A group's place: the group's items in that rank.
    if let Some(it) = layers.items.get(item).filter(|it| it.skeleton) {
        let (Some(&g), Some(next)) = (it.groups.last(), if before { it.rank.checked_sub(1) } else { it.rank.checked_add(1) }) else {
            return Vec::new();
        };
        return layers
            .ranks
            .get(next)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&o| layers.items.get(o).is_some_and(|o| o.groups.contains(&g)))
            .collect();
    }
    let mut found = Vec::new();
    for arrow in layers.arrows.iter().filter(|a| !a.back && !a.looped) {
        for pair in arrow.path.windows(2) {
            if let [a, b] = *pair {
                if before && b == item {
                    found.push(a);
                } else if !before && a == item {
                    found.push(b);
                }
            }
        }
    }
    found
}

/// Orders each rank by the average place of its items' neighbours, sweeping down and up the ranks;
/// a group's items stay together, the group placed by their average, and items with no neighbours
/// there keep their places.
fn order(layers: &mut Layers) {
    add_skeletons(layers);
    let places = Places::of(layers);
    for pass in 0..ORDER_PASSES {
        let down = pass % 2 == 0;
        let count = layers.ranks.len();
        for step in 1..count {
            let r = if down { step } else { count - 1 - step };
            let place: HashMap<usize, f32> = place_in_rank(layers, if down { r - 1 } else { r + 1 });
            let Some(rank) = layers.ranks.get(r).cloned() else { continue };
            let keyed: Vec<Keyed> = rank
                .iter()
                .map(|&item| {
                    let near: Vec<f32> = neighbours(layers, item, down).iter().filter_map(|n| place.get(n).copied()).collect();
                    ((!near.is_empty()).then(|| near.iter().sum::<f32>() / near.len() as f32), item)
                })
                .collect();
            let sorted = by_groups(layers, keyed, 0, &places);
            if let Some(slot) = layers.ranks.get_mut(r) {
                *slot = sorted;
            }
        }
    }
}

/// An item of a rank with the key it is ordered by, when it has one: the average place of its
/// neighbours in the rank before (or after).
type Keyed = (Option<f32>, usize);

/// What orders the groups of a rank among themselves: each group's place among the groups beside
/// it ([`sibling_places`]), and for each stand-in the two ends of its arrow.
struct Places {
    group: Vec<usize>,
    ends: Vec<Option<(usize, usize)>>,
}

impl Places {
    fn of(layers: &Layers) -> Self {
        let mut ends = vec![None; layers.items.len()];
        for arrow in layers.arrows.iter().filter(|a| !a.looped && a.path.len() > 2) {
            let (Some(&first), Some(&last)) = (arrow.path.first(), arrow.path.last()) else { continue };
            for &s in arrow.path.iter().skip(1).take(arrow.path.len() - 2) {
                if let Some(e) = ends.get_mut(s) {
                    *e = Some((first, last));
                }
            }
        }
        Self { group: sibling_places(layers), ends }
    }

    /// Between which places of the groups at nesting `depth` stand-in `item` belongs: those its
    /// arrow's two ends are in, when both are in one there (and not the same).
    fn between(&self, layers: &Layers, item: usize, depth: usize) -> Option<(usize, usize)> {
        let (first, last) = self.ends.get(item).copied().flatten()?;
        let group = |i: usize| layers.items.get(i).and_then(|it| it.groups.get(depth)).copied();
        let (a, b) = (self.group.get(group(first)?).copied()?, self.group.get(group(last)?).copied()?);
        (a != b).then(|| (a.min(b), a.max(b)))
    }
}

/// A group at some depth (or none: one item alone) and its items in a rank, in order.
type Members = (Option<usize>, Vec<usize>);

/// `keyed` items (in their present order) ordered as Mermaid orders a rank: the items of each group
/// (at nesting `depth` and below) kept together and ordered among themselves first, then the groups
/// and the items in none [`interleaved`], a group by the average key of its items that have one.
/// The groups then take the places among themselves `places` gives them, the same in every rank,
/// so each group's frame can hold its own without the others in the way.
fn by_groups(layers: &Layers, keyed: Vec<Keyed>, depth: usize, places: &Places) -> Vec<usize> {
    // Blocks: one per group at this depth, one per item in none.
    let mut blocks: Vec<(Option<usize>, Vec<Keyed>)> = Vec::new();
    for (key, item) in keyed {
        let group = layers.items.get(item).and_then(|i| i.groups.get(depth)).copied();
        match blocks.iter_mut().find(|(g, _)| group.is_some() && *g == group) {
            Some((_, list)) => list.push((key, item)),
            None => blocks.push((group, vec![(key, item)])),
        }
    }
    let entries: Vec<(Option<f32>, Members)> = blocks
        .into_iter()
        .map(|(group, list)| {
            let keys: Vec<f32> = list.iter().filter_map(|(k, _)| *k).collect();
            let key = (!keys.is_empty()).then(|| keys.iter().sum::<f32>() / keys.len() as f32);
            let items = if group.is_some() { by_groups(layers, list, depth + 1, places) } else { list.into_iter().map(|(_, i)| i).collect() };
            (key, (group, items))
        })
        .collect();
    let mut sorted = interleaved(entries);
    // The groups into their own places, where groups are.
    let slots: Vec<usize> = (0..sorted.len()).filter(|&k| sorted.get(k).is_some_and(|e| e.0.is_some())).collect();
    let mut groups: Vec<Members> = slots.iter().filter_map(|&k| sorted.get_mut(k).map(std::mem::take)).collect();
    groups.sort_by_key(|(g, _)| g.and_then(|g| places.group.get(g).copied()).unwrap_or(usize::MAX));
    for (&k, entry) in slots.iter().zip(groups) {
        if let Some(slot) = sorted.get_mut(k) {
            *slot = entry;
        }
    }
    between_its_groups(layers, &mut sorted, depth, places);
    sorted.into_iter().flat_map(|(_, items)| items).collect()
}

/// Moves each stand-in of an arrow between two groups (at nesting `depth`) to the nearest place in
/// the rank between them: after the groups placed before both, before those placed after both, so
/// the arrow runs down the gap between them rather than round the others.
fn between_its_groups(layers: &Layers, blocks: &mut Vec<Members>, depth: usize, places: &Places) {
    let place_of = |block: &Members| block.0.and_then(|g| places.group.get(g).copied());
    let movers: Vec<usize> = blocks
        .iter()
        .filter(|(g, items)| g.is_none() && items.len() == 1)
        .filter_map(|(_, items)| items.first().copied())
        .filter(|&i| layers.items.get(i).is_some_and(|it| it.stand_in && !it.skeleton))
        .collect();
    for item in movers {
        let Some((lo, hi)) = places.between(layers, item, depth) else { continue };
        let Some(now) = blocks.iter().position(|(g, items)| g.is_none() && items.first() == Some(&item)) else { continue };
        let block = blocks.remove(now);
        // A place `k` (before block `k`) is between the two when no group placed after both comes
        // before it and none placed before both after it.
        let fits =
            |k: usize| blocks.iter().take(k).filter_map(place_of).all(|p| p < hi) && blocks.iter().skip(k).filter_map(place_of).all(|p| p > lo);
        let best = (0..=blocks.len()).filter(|&k| fits(k)).min_by_key(|&k| k.abs_diff(now)).unwrap_or(now);
        blocks.insert(best.min(blocks.len()), block);
    }
}

/// Keeps a place for each group in each rank its frame crosses that none of its own items is in
/// (a skeleton item in the group), innermost groups first, so the ranks' order says on which side
/// of the frame the items there are.
fn add_skeletons(layers: &mut Layers) {
    let mut by_size: Vec<usize> = (0..layers.groups.len()).collect();
    by_size.sort_by_key(|&g| layers.groups.get(g).map_or(0, |gr| gr.members.len()));
    for g in by_size {
        let Some((first, last)) = rank_span(layers, g) else { continue };
        let chain = group_chain(layers, g);
        for r in first..=last {
            let empty = layers.ranks.get(r).is_some_and(|rank| !rank.iter().any(|&i| layers.items.get(i).is_some_and(|it| it.groups.contains(&g))));
            if !empty {
                continue;
            }
            layers.items.push(Item {
                size: at(0.0, 0.0),
                rank: r,
                cross: 0.0,
                spreads: false,
                stand_in: true,
                skeleton: true,
                groups: chain.clone(),
                room: 0.0,
                lane_room: 0.0,
                reach: [0.0; 2],
            });
            let id = layers.items.len() - 1;
            if let Some(rank) = layers.ranks.get_mut(r) {
                rank.push(id);
            }
        }
    }
}

/// Takes the skeleton items out again, once the ranks are lined up.
fn drop_skeletons(layers: &mut Layers) {
    let Some(first) = layers.items.iter().position(|it| it.skeleton) else { return };
    layers.items.truncate(first);
    for rank in &mut layers.ranks {
        rank.retain(|&i| i < first);
    }
}

/// The first and last ranks of a group's members.
fn rank_span(layers: &Layers, g: usize) -> Option<(usize, usize)> {
    let ranks = layers.groups.get(g)?.members.iter().filter_map(|&m| layers.items.get(m)).map(|it| it.rank);
    Some((ranks.clone().min()?, ranks.max()?))
}

/// `g` and the groups holding it, outermost first.
fn group_chain(layers: &Layers, g: usize) -> Vec<usize> {
    let mut chain = vec![g];
    let mut at = layers.groups.get(g).and_then(|gr| gr.parent);
    while let Some(p) = at {
        if chain.contains(&p) || chain.len() > layers.groups.len() {
            break;
        }
        chain.push(p);
        at = layers.groups.get(p).and_then(|gr| gr.parent);
    }
    chain.reverse();
    chain
}

/// Each group's place among the groups beside it (with the same group holding them): the order
/// that keeps those linked by arrows nearest one another, the more arrows the nearer, and of
/// orders as good the one nearest the order they were written in.
fn sibling_places(layers: &Layers) -> Vec<usize> {
    let n = layers.groups.len();
    let mut places: Vec<usize> = (0..n).collect();
    for parent in std::iter::once(None).chain((0..n).map(Some)) {
        let children: Vec<usize> = (0..n).filter(|&g| layers.groups.get(g).is_some_and(|gr| gr.parent == parent)).collect();
        if children.len() < 2 {
            continue;
        }
        // The child of `parent` an item is in.
        let child_of = |item: usize| {
            let chain = &layers.items.get(item)?.groups;
            let at = match parent {
                None => 0,
                Some(p) => chain.iter().position(|&g| g == p)? + 1,
            };
            children.iter().position(|c| chain.get(at) == Some(c))
        };
        let mut links = vec![vec![0.0f32; children.len()]; children.len()];
        for arrow in layers.arrows.iter().filter(|a| !a.looped) {
            let (Some(a), Some(b)) = (arrow.path.first().and_then(|&i| child_of(i)), arrow.path.last().and_then(|&i| child_of(i))) else { continue };
            if a != b {
                for (x, y) in [(a, b), (b, a)] {
                    if let Some(l) = links.get_mut(x).and_then(|row| row.get_mut(y)) {
                        *l += 1.0;
                    }
                }
            }
        }
        for (pos, k) in nearest_order(&links).into_iter().enumerate() {
            if let Some(slot) = children.get(k).and_then(|&g| places.get_mut(g)) {
                *slot = pos;
            }
        }
    }
    places
}

/// The order of `links.len()` things that puts linked ones nearest (the sum of links times how far
/// apart), and of orders as good the one with fewest pairs turned round; as they are past seven.
fn nearest_order(links: &[Vec<f32>]) -> Vec<usize> {
    let k = links.len();
    let mut order: Vec<usize> = (0..k).collect();
    if k > 7 {
        return order;
    }
    let cost = |order: &[usize]| {
        let mut pos = vec![0usize; k];
        for (p, &t) in order.iter().enumerate() {
            if let Some(slot) = pos.get_mut(t) {
                *slot = p;
            }
        }
        let mut total = 0.0;
        let mut turned = 0;
        for a in 0..k {
            for b in a + 1..k {
                let (pa, pb) = (pos.get(a).copied().unwrap_or(0), pos.get(b).copied().unwrap_or(0));
                total += links.get(a).and_then(|r| r.get(b)).copied().unwrap_or(0.0) * pa.abs_diff(pb) as f32;
                turned += usize::from(pa > pb);
            }
        }
        (total, turned)
    };
    let mut best = (order.clone(), cost(&order));
    // Every order, in turn (the next permutation in lexical order).
    while let Some(i) = (1..k).rev().find(|&i| order.get(i - 1) < order.get(i)) {
        let Some(j) = (i..k).rev().find(|&j| order.get(j) > order.get(i - 1)) else { break };
        order.swap(i - 1, j);
        if let Some(tail) = order.get_mut(i..) {
            tail.reverse();
        }
        let c = cost(&order);
        if c.0 < best.1.0 - 1e-3 || (c.0 < best.1.0 + 1e-3 && c.1 < best.1.1) {
            best = (order.clone(), c);
        }
    }
    best.0
}

/// Entries put in order as Mermaid puts them: those with a key by their keys, those without kept in
/// the places they had, so nodes with no arrows stay in the order they were written.
fn interleaved<T>(entries: Vec<(Option<f32>, T)>) -> Vec<T> {
    let count = entries.len();
    let (mut sortable, mut kept) = (Vec::new(), Vec::new());
    for (pos, (key, entry)) in entries.into_iter().enumerate() {
        match key {
            Some(key) => sortable.push((key, entry)),
            None => kept.push((pos, entry)),
        }
    }
    // A stable sort: entries with equal keys keep their order.
    sortable.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut kept = kept.into_iter().peekable();
    let mut sorted = sortable.into_iter().map(|(_, entry)| entry);
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let due = kept.peek().is_some_and(|(pos, _)| *pos <= out.len());
        let next = if due { kept.next().map(|(_, e)| e) } else { sorted.next().or_else(|| kept.next().map(|(_, e)| e)) };
        let Some(entry) = next else { break };
        out.push(entry);
    }
    out
}

/// Notes on each item how far across the flow the labels sitting over and under it reach: the label
/// of an arrow to the next rank is on its straight run, over the node it goes into, or under the
/// node it leaves when that has no other arrow and several come into the other ([`route`] bends
/// them so), at the arrow's port there.
fn label_reach(layers: &mut Layers) {
    let plain: Vec<&Arrow> = layers.arrows.iter().filter(|a| !a.back && !a.looped).collect();
    let count = |item: usize, out: bool| plain.iter().filter(|a| if out { a.path.first() } else { a.path.last() } == Some(&item)).count();
    let mut notes: Vec<(usize, usize, f32)> = Vec::new();
    for arrow in plain.iter().filter(|a| a.label_at.is_none()) {
        let (Some(label), Some(&first), Some(&last)) = (arrow.label, arrow.path.first(), arrow.path.last()) else { continue };
        let (outs, ins) = (count(first, true), count(last, false));
        let (item, side, n) = if ins > 1 && outs < 2 { (first, 1, outs) } else { (last, 0, ins) };
        // Its port as far off the middle as the item's ports go.
        let off = layers.items.get(item).map_or(0.0, |it| (port(it, n.saturating_sub(1), n) - it.cross).abs());
        notes.push((item, side, label.cross / 2.0 + off));
    }
    for (item, side, reach) in notes {
        if let Some(r) = layers.items.get_mut(item).and_then(|it| it.reach.get_mut(side)) {
            *r = r.max(reach);
        }
    }
}

/// How far apart the middles of two neighbours of a rank, `a` before `b`, must be: their boxes
/// with the room between them, and the labels over or under either clear of the other's (or its
/// box's width, where its arrows come and go).
fn apart(layers: &Layers, a: &Item, b: &Item) -> f32 {
    let boxes = a.size.cross / 2.0 + a.room + gap(layers, a, b) + b.size.cross / 2.0;
    let labels = (0..2)
        .filter(|&s| a.reach.get(s).is_some_and(|r| *r > 0.0) || b.reach.get(s).is_some_and(|r| *r > 0.0))
        .map(|s| {
            let wing = |it: &Item| it.reach.get(s).copied().unwrap_or(0.0).max(it.size.cross / 2.0);
            wing(a) + wing(b) + LABEL_GAP
        })
        .fold(0.0, f32::max);
    boxes.max(labels)
}

/// The places of a rank's items, `0, 1, 2…`.
fn place_in_rank(layers: &Layers, r: usize) -> HashMap<usize, f32> {
    layers.ranks.get(r).map(|rank| rank.iter().enumerate().map(|(pos, &i)| (i, pos as f32)).collect()).unwrap_or_default()
}

/// The room between two neighbours of a rank, `a` before `b`: more where they are on either side
/// of a group's frame (its padding, and its title when that is on the side `b` enters).
fn gap(layers: &Layers, a: &Item, b: &Item) -> f32 {
    let base = if a.stand_in || b.stand_in { PASS_GAP } else { NODE_GAP };
    let common = shared(&a.groups, &b.groups).len();
    let leaving = a.groups.len().saturating_sub(common);
    let entering: Vec<usize> = b.groups.iter().skip(common).copied().collect();
    let titles: f32 =
        if layers.title_side == TitleSide::CrossLow { entering.iter().filter_map(|g| layers.groups.get(*g)).map(title_room).sum() } else { 0.0 };
    base + GROUP_PAD * (leaving + entering.len()) as f32 + titles
}

/// The room a group's title takes at its frame's top (the renderer draws it 12 below the top).
fn title_room(group: &Group) -> f32 {
    if group.title.1 > 0.0 { 12.0 + group.title.1 + TITLE_BELOW - GROUP_PAD } else { 0.0 }
}

/// Places each rank's items across the flow, in their order, as near the middle of the items they
/// link to as the room between them lets: a node leading to two sits between them, a chain runs
/// straight.
fn line_up(layers: &mut Layers) {
    for r in 0..layers.ranks.len() {
        let wanted: Vec<f32> = vec![f32::NAN; layers.ranks.get(r).map_or(0, Vec::len)];
        settle(layers, r, &wanted);
    }
    if !layers.groups.is_empty() && line_up_in_frames(layers) {
        return;
    }
    for pass in 0..ALIGN_PASSES {
        let down = pass % 2 == 0;
        let count = layers.ranks.len();
        for step in 0..count {
            let r = if down { step } else { count - 1 - step };
            let Some(rank) = layers.ranks.get(r).cloned() else { continue };
            let wanted: Vec<f32> = rank
                .iter()
                .map(|&item| {
                    let mut near = neighbours(layers, item, true);
                    near.extend(neighbours(layers, item, false));
                    let places: Vec<f32> = near.iter().filter_map(|&n| layers.items.get(n)).map(|n| n.cross).collect();
                    median(places)
                })
                .collect();
            settle(layers, r, &wanted);
        }
    }
}

/// Lines up the ranks as [`line_up`] does, but with each group's frame in the way: its two sides
/// across the flow, the same in every rank its frame crosses, hold its own items and keep the rest
/// out, and the frames of groups side by side keep apart, in the order the ranks give them.
///
/// Each arrow between neighbouring ranks pulls its two ends together, both alike (so nothing
/// drifts), as hard as [`pull`] weighs it; each pass moves every item halfway to where its arrows
/// would have it, as near as the constraints let, until the drawing settles. `false` when the
/// constraints can't all hold (then the ranks are as they were).
fn line_up_in_frames(layers: &mut Layers) -> bool {
    let n = layers.items.len();
    let gaps = frame_gaps(layers);
    // Each item's arrows: the item at the other end and the pull.
    let mut links: Vec<Vec<(usize, f32)>> = vec![Vec::new(); n];
    for arrow in layers.arrows.iter().filter(|a| !a.back && !a.looped) {
        for pair in arrow.path.windows(2) {
            if let [a, b] = *pair {
                let w = pull(layers, a, b);
                if let Some(l) = links.get_mut(a) {
                    l.push((b, w));
                }
                if let Some(l) = links.get_mut(b) {
                    l.push((a, w));
                }
            }
        }
    }
    let mut walls: Vec<f32> = (0..layers.groups.len())
        .flat_map(|g| {
            let (lo, hi) = own_extent(layers, g);
            [lo, hi]
        })
        .collect();
    let passes = FRAME_PASSES.min(FRAME_WORK / (n + walls.len() + gaps.len()).max(1)).max(8);
    for pass in 0..passes {
        let mut desired: Vec<f32> = Vec::with_capacity(n + walls.len());
        let mut weights: Vec<f32> = Vec::with_capacity(n + walls.len());
        for (item, its) in layers.items.iter().zip(&links) {
            // Each arrow weighed by how far apart its ends are (least total length, as a median
            // has it, rather than least squares), and a little by its square (between two pulling
            // alike, the middle).
            let (mut total, mut sum) = (0.0, 0.0);
            for &(o, w) in its {
                let Some(other) = layers.items.get(o) else { continue };
                let k = w * (1.0 / (other.cross - item.cross).abs().max(STRAIGHT) + SQUARE_PULL);
                total += k;
                sum += k * other.cross;
            }
            if pass == 0 || total <= 0.0 {
                desired.push(item.cross);
                weights.push(0.01);
                continue;
            }
            desired.push((item.cross + sum / total) / 2.0);
            weights.push(total);
        }
        desired.extend(walls.iter().copied());
        weights.extend(std::iter::repeat_n(1e-4, walls.len()));
        let Some(x) = separation::solve(&desired, &weights, &gaps) else { return false };
        // Settled once all move alike (the drawing may still move as a whole).
        let (lo, hi) = layers
            .items
            .iter()
            .zip(&x)
            .filter(|(it, _)| !it.skeleton)
            .fold((f32::MAX, f32::MIN), |(lo, hi), (it, v)| (lo.min(v - it.cross), hi.max(v - it.cross)));
        for (item, &v) in layers.items.iter_mut().zip(&x) {
            item.cross = v;
        }
        walls.clear();
        walls.extend(x.iter().skip(n).copied());
        if pass > 0 && hi - lo < SETTLED {
            break;
        }
    }
    true
}

/// How hard the arrow between neighbouring items `a` and `b` pulls them into line: as Gansner's
/// network simplex has it, more where it runs on through stand-ins (2 to one, 8 between two), so a
/// long arrow runs straight and bends near its ends; and less where it leaves a group, so a chain
/// inside a group runs straight and the arrow out bends in the gap between the frames.
fn pull(layers: &Layers, a: usize, b: usize) -> f32 {
    let (Some(ia), Some(ib)) = (layers.items.get(a), layers.items.get(b)) else { return 0.0 };
    let base = match (ia.stand_in, ib.stand_in) {
        (true, true) => 8.0,
        (false, false) => 1.0,
        _ => 2.0,
    };
    if ia.groups == ib.groups { base } else { base * LEAVING_PULL }
}

/// How far across the flow a group's own items reach, its padding with them (where its frame's
/// sides start).
fn own_extent(layers: &Layers, g: usize) -> (f32, f32) {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for item in layers.items.iter().filter(|it| it.groups.contains(&g)) {
        lo = lo.min(item.cross - item.size.cross / 2.0 - GROUP_PAD);
        hi = hi.max(item.cross + item.size.cross / 2.0 + item.room + GROUP_PAD);
    }
    if lo > hi { (0.0, 0.0) } else { (lo, hi) }
}

/// The constraints [`line_up_in_frames`] keeps, on the items (by their numbers) and each group's
/// two sides (after them, two for each group): each rank's items apart in their order, each
/// group's own items and groups inside its sides with its padding (and its title, on that side),
/// as wide as its title, the items beside it outside, and the frames beside it apart.
fn frame_gaps(layers: &Layers) -> Vec<separation::Gap> {
    use separation::Gap;
    let n = layers.items.len();
    let sides = |g: usize| (n + 2 * g, n + 2 * g + 1);
    let mut gaps = Vec::new();
    for rank in &layers.ranks {
        let real: Vec<usize> = rank.iter().copied().filter(|&i| layers.items.get(i).is_some_and(|it| !it.skeleton)).collect();
        for pair in real.windows(2) {
            if let [a, b] = *pair
                && let (Some(ia), Some(ib)) = (layers.items.get(a), layers.items.get(b))
            {
                gaps.push(Gap { left: a, right: b, gap: apart(layers, ia, ib) });
            }
        }
    }
    let crosslow = layers.title_side == TitleSide::CrossLow;
    for (g, group) in layers.groups.iter().enumerate() {
        let (lo, hi) = sides(g);
        let title = if crosslow { title_room(group) } else { 0.0 };
        gaps.push(Gap { left: lo, right: hi, gap: if crosslow { 0.0 } else { group.title.0 + 2.0 * GROUP_PAD } });
        for (i, item) in layers.items.iter().enumerate().filter(|(_, it)| it.groups.last() == Some(&g)) {
            // A skeleton anywhere inside; an arrow passing clear of the sides; a node with the padding.
            let (before, after) = match (item.skeleton, item.stand_in && item.size.main <= 0.0) {
                (true, _) => (0.0, 0.0),
                (false, true) => (PASS_GAP, PASS_GAP),
                (false, false) => (GROUP_PAD + title, GROUP_PAD),
            };
            gaps.push(Gap { left: lo, right: i, gap: before + item.size.cross / 2.0 });
            gaps.push(Gap { left: i, right: hi, gap: item.size.cross / 2.0 + item.room + after });
        }
        for (c, _) in layers.groups.iter().enumerate().filter(|(_, child)| child.parent == Some(g)) {
            let (clo, chi) = sides(c);
            gaps.push(Gap { left: lo, right: clo, gap: GROUP_PAD + title });
            gaps.push(Gap { left: chi, right: hi, gap: GROUP_PAD });
        }
        // In each rank its frame crosses, the items beside its own outside it.
        let Some((first, last)) = rank_span(layers, g) else { continue };
        for rank in layers.ranks.iter().take(last + 1).skip(first) {
            let inside = |i: &usize| layers.items.get(*i).is_some_and(|it| it.groups.contains(&g));
            let (Some(start), Some(end)) = (rank.iter().position(inside), rank.iter().rposition(inside)) else { continue };
            let beside = |i: Option<&usize>| i.copied().filter(|&i| layers.items.get(i).is_some_and(|it| !it.skeleton));
            let clear = |it: &Item| if it.stand_in && it.size.main <= 0.0 { PASS_GAP } else { NODE_GAP / 2.0 };
            if let Some(j) = beside(start.checked_sub(1).and_then(|k| rank.get(k)))
                && let Some(it) = layers.items.get(j)
            {
                gaps.push(Gap { left: j, right: lo, gap: it.size.cross / 2.0 + it.room + clear(it) });
            }
            if let Some(j) = beside(rank.get(end + 1))
                && let Some(it) = layers.items.get(j)
            {
                gaps.push(Gap { left: hi, right: j, gap: it.size.cross / 2.0 + clear(it) });
            }
        }
    }
    // Frames side by side, in their places, apart.
    let places = sibling_places(layers);
    for g in 0..layers.groups.len() {
        for h in 0..layers.groups.len() {
            let (Some(a), Some(b)) = (layers.groups.get(g), layers.groups.get(h)) else { continue };
            let (Some(sa), Some(sb)) = (rank_span(layers, g), rank_span(layers, h)) else { continue };
            let before = places.get(g) < places.get(h);
            if g != h && a.parent == b.parent && before && sa.0 <= sb.1 && sb.0 <= sa.1 {
                gaps.push(Gap { left: sides(g).1, right: sides(h).0, gap: NODE_GAP / 2.0 });
            }
        }
    }
    gaps
}

/// The middle of `places` (between the middle two of an even count), NaN for none. The median
/// rather than the mean keeps a chain straight where a node also leads off to one side (a decision's
/// "no").
fn median(mut places: Vec<f32>) -> f32 {
    places.sort_by(f32::total_cmp);
    let n = places.len();
    match (places.get(n.saturating_sub(1) / 2), places.get(n / 2)) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        _ => f32::NAN,
    }
}

/// How much an item's wish counts when items of a rank crowd one another: a node leading on (or a
/// stand-in, an arrow running through) far more than a node at the end of a branch, so a chain
/// runs straight and the branch's last node moves aside.
fn weight(layers: &Layers, item: usize) -> f32 {
    let links = neighbours(layers, item, true).len() + neighbours(layers, item, false).len();
    if links > 1 { 100.0 } else { 1.0 }
}

/// Puts rank `r`'s items as near where `wanted` says (NaN: where they are) as their order and the
/// room between them let: the places with the least weighted squared distance from the wishes
/// (pooling neighbours that crowd one another, as isotonic regression does).
fn settle(layers: &mut Layers, r: usize, wanted: &[f32]) {
    let Some(rank) = layers.ranks.get(r).cloned() else { return };
    // Each item's least distance from the first, and its wish less that.
    let mut offset = 0.0;
    let mut offsets: Vec<f32> = Vec::with_capacity(rank.len());
    let mut prev: Option<&Item> = None;
    // Pools of neighbours: their common wish (less offsets), weight, and how many.
    let mut pools: Vec<(f32, f32, usize)> = Vec::with_capacity(rank.len());
    for (pos, &i) in rank.iter().enumerate() {
        let Some(item) = layers.items.get(i) else { return };
        if let Some(p) = prev {
            offset += apart(layers, p, item);
        }
        offsets.push(offset);
        prev = Some(item);
        let (wish, w) = match wanted.get(pos).copied().filter(|w| w.is_finite()) {
            Some(wish) => (wish, weight(layers, i)),
            None => (item.cross, 0.01),
        };
        pools.push((wish - offset, w, 1));
        // A pool wishing to be before the one before it joins it.
        while let [.., (a, wa, na), (b, wb, nb)] = pools[..]
            && a > b
        {
            pools.truncate(pools.len() - 2);
            pools.push(((a * wa + b * wb) / (wa + wb), wa + wb, na + nb));
        }
    }
    let mut pos = 0;
    for (value, _, n) in pools {
        for _ in 0..n {
            if let (Some(&i), Some(off)) = (rank.get(pos), offsets.get(pos))
                && let Some(item) = layers.items.get_mut(i)
            {
                item.cross = value + off;
            }
            pos += 1;
        }
    }
}

/// An item's extent across the flow, with the room kept after it.
fn span(item: &Item) -> (f32, f32) {
    (item.cross - item.size.cross / 2.0, item.cross + item.size.cross / 2.0 + item.room)
}

/// Closes the empty bands across the flow: where nothing of any rank lies over a stretch wider than
/// the neighbours on either side of it need between them (lining up moves a rank's nodes towards
/// those they link to, never towards one another), everything beyond it moves back.
fn close_gaps(layers: &mut Layers) {
    let mut spans: Vec<(f32, f32)> = layers.items.iter().map(span).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands: Vec<(f32, f32)> = Vec::new();
    let mut reach: Option<f32> = None;
    for (lo, hi) in spans {
        if let Some(end) = reach
            && lo > end
        {
            bands.push((end, lo));
        }
        reach = Some(reach.map_or(hi, |end| end.max(hi)));
    }
    // How far each band closes: as far as the neighbours of each rank across it let.
    let mut closings: Vec<(f32, f32)> = Vec::new();
    for (lo, hi) in bands {
        let mut close = hi - lo - NODE_GAP;
        for pair in layers.ranks.iter().flat_map(|rank| rank.windows(2)) {
            if let [a, b] = *pair
                && let (Some(ia), Some(ib)) = (layers.items.get(a), layers.items.get(b))
                && span(ia).1 <= lo + 0.5
                && span(ib).0 >= hi - 0.5
            {
                close = close.min(ib.cross - ia.cross - apart(layers, ia, ib));
            }
        }
        if close > 0.5 {
            closings.push((hi, close));
        }
    }
    for item in &mut layers.items {
        let low = span(item).0;
        item.cross -= closings.iter().filter(|(at, _)| low >= at - 0.5).map(|(_, by)| by).sum::<f32>();
    }
}

/// Moves out of the way an item whose arrow comes down through another arrow's label, over the node
/// they both go into (it comes down at its own place across the flow and bends in just before the
/// node, below the label): to the side of the label it is on, the items after it in its rank as far
/// as they then need.
fn clear_labels(layers: &mut Layers) {
    let plain: Vec<usize> = (0..layers.arrows.len()).filter(|&i| layers.arrows.get(i).is_some_and(|a| !a.back && !a.looped)).collect();
    let count = |layers: &Layers, item: usize, out: bool| {
        plain.iter().filter_map(|&i| layers.arrows.get(i)).filter(|a| if out { a.path.first() } else { a.path.last() } == Some(&item)).count()
    };
    for &j in &plain {
        let Some(arrow) = layers.arrows.get(j) else { continue };
        let (Some(label), None, Some(&first), Some(&last)) = (arrow.label, arrow.label_at, arrow.path.first(), arrow.path.last()) else { continue };
        // Its label is over the node it goes into, which others come into too.
        if count(layers, last, false) < 2 || count(layers, first, true) < 2 {
            continue;
        }
        let port = port_of(layers, last, j, false);
        let (lo, hi) = (port - label.cross / 2.0 - LABEL_GAP, port + label.cross / 2.0 + LABEL_GAP);
        for &i in plain.iter().filter(|&&i| i != j) {
            let Some(other) = layers.arrows.get(i) else { continue };
            let Some(&from) = other.path.iter().rev().nth(1) else { continue };
            // One with its own label there bends at its start and comes down at the node instead.
            let own = other.path.len() == 2 && other.label.is_some() && count(layers, from, true) > 1;
            if other.path.last() != Some(&last) || own {
                continue;
            }
            let at = port_of(layers, from, i, true);
            if at > lo && at < hi {
                shift(layers, from, if at >= port { hi - at } else { lo - at });
            }
        }
    }
}

/// Moves `item` across the flow by `by`, and the items of its rank beyond it on that side as far as
/// they then need to keep apart.
fn shift(layers: &mut Layers, item: usize, by: f32) {
    let Some(rank) = layers.items.get(item).and_then(|it| layers.ranks.get(it.rank)).cloned() else { return };
    let Some(at) = rank.iter().position(|&i| i == item) else { return };
    if let Some(it) = layers.items.get_mut(item) {
        it.cross += by;
    }
    let onward: Vec<usize> = if by > 0.0 { rank.iter().skip(at).copied().collect() } else { rank.iter().take(at + 1).rev().copied().collect() };
    for pair in onward.windows(2) {
        let [near, next] = *pair else { continue };
        let (Some(a), Some(b)) = (layers.items.get(near), layers.items.get(next)) else { continue };
        let need = if by > 0.0 { a.cross + apart(layers, a, b) - b.cross } else { a.cross - apart(layers, b, a) - b.cross };
        if let Some(it) = layers.items.get_mut(next) {
            it.cross += if by > 0.0 { need.max(0.0) } else { need.min(0.0) };
        }
    }
}

/// Where each rank's middle is along the flow: each rank as deep as its deepest node, with room
/// after it for the labels of the arrows leaving it, and round the groups starting and ending at it.
fn rank_mains(layers: &Layers) -> Vec<f32> {
    let count = layers.ranks.len();
    let depth: Vec<f32> = (0..count)
        .map(|r| layers.ranks.get(r).map_or(0.0, |rank| rank.iter().filter_map(|&i| layers.items.get(i)).map(|i| i.size.main).fold(0.0, f32::max)))
        .collect();
    // The room for the labels of the arrows leaving each rank, if any.
    let mut labels: Vec<Option<f32>> = vec![None; count];
    for arrow in layers.arrows.iter().filter(|a| !a.back && !a.looped && a.label_at.is_none()) {
        if let (Some(label), Some(&first)) = (arrow.label, arrow.path.first()) {
            let r = layers.items.get(first).map_or(0, |i| i.rank);
            let siblings = layers.arrows.iter().filter(|a| !a.back && !a.looped && a.path.first() == Some(&first)).count();
            let stagger = STAGGER * siblings.saturating_sub(1).min(STAGGER_MAX) as f32;
            if let Some(slot) = labels.get_mut(r) {
                *slot = Some(slot.unwrap_or(RANK_GAP).max(label.main + 2.0 * LABEL_MARGIN + JOG + stagger));
            }
        }
    }
    // Arrows coming into a node of a group across its title bend before its frame
    // ([`clear_of_titles`]), or leaving one that way after it: room there for a fan of them to bend
    // apart, with a label on the stretch before.
    let mut fans = vec![0.0f32; count];
    for group in layers.groups.iter().filter(|g| g.title.1 > 0.0) {
        let ranks = group.members.iter().filter_map(|&m| layers.items.get(m)).map(|i| i.rank);
        let (Some(first), Some(last)) = (ranks.clone().min(), ranks.max()) else { continue };
        let (into, rank, gap) = match layers.title_side {
            TitleSide::MainLow => (true, first, first.checked_sub(1)),
            TitleSide::MainHigh => (false, last, Some(last)),
            TitleSide::CrossLow => continue,
        };
        let Some(gap) = gap else { continue };
        for &m in group.members.iter().filter(|&&m| layers.items.get(m).is_some_and(|i| i.rank == rank)) {
            let fan: Vec<&Arrow> = layers
                .arrows
                .iter()
                .filter(|a| !a.back && !a.looped && if into { a.path.last() == Some(&m) } else { a.path.first() == Some(&m) })
                .collect();
            if fan.len() < 2 {
                continue;
            }
            let bend = staggered(fan.len() - 1);
            let label = fan.iter().filter(|a| a.label_at.is_none()).filter_map(|a| a.label).map(|l| l.main + 2.0 * LABEL_MARGIN).fold(0.0, f32::max);
            if let Some(slot) = fans.get_mut(gap) {
                *slot = slot.max(bend + bend.max(label));
            }
        }
    }
    // A group's frame, and its title, before its first rank and after its last.
    let mut before = vec![0.0f32; count];
    let mut after = vec![0.0f32; count];
    for group in &layers.groups {
        let ranks = group.members.iter().filter_map(|&m| layers.items.get(m)).map(|i| i.rank);
        let (Some(first), Some(last)) = (ranks.clone().min(), ranks.max()) else { continue };
        let title = title_room(group);
        let (start, end) = match layers.title_side {
            TitleSide::MainLow => (GROUP_PAD + title, GROUP_PAD),
            TitleSide::MainHigh => (GROUP_PAD, GROUP_PAD + title),
            TitleSide::CrossLow => (GROUP_PAD, GROUP_PAD),
        };
        if let Some(b) = before.get_mut(first) {
            *b += start;
        }
        if let Some(a) = after.get_mut(last) {
            *a += end;
        }
    }
    let mut mains = Vec::with_capacity(count);
    let mut edge = before.first().copied().unwrap_or(0.0);
    for r in 0..count {
        let d = depth.get(r).copied().unwrap_or(0.0);
        mains.push(edge + d / 2.0);
        let frames = after.get(r).copied().unwrap_or(0.0) + before.get(r + 1).copied().unwrap_or(0.0);
        // Labels go between the frames; without, frames come closer than nodes.
        let between = match labels.get(r).copied().flatten() {
            Some(room) => room,
            None if frames > 0.0 => FRAME_GAP,
            None => RANK_GAP,
        }
        .max(fans.get(r).copied().unwrap_or(0.0));
        edge += d + frames + between;
    }
    mains
}

/// The frame of `group` (main and cross, low and high) round its members and the groups it holds,
/// with its padding and its title.
fn frame_of(layers: &Layers, mains: &[f32], g: usize) -> Option<[f32; 4]> {
    let group = layers.groups.get(g)?;
    let mut f = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for &m in &group.members {
        let item = layers.items.get(m)?;
        let main = mains.get(item.rank).copied()?;
        f[0] = f[0].min(main - item.size.main / 2.0);
        f[1] = f[1].min(item.cross - item.size.cross / 2.0);
        f[2] = f[2].max(main + item.size.main / 2.0);
        f[3] = f[3].max(item.cross + item.size.cross / 2.0 + item.room);
    }
    // The groups inside it, with their own frames.
    for (c, child) in layers.groups.iter().enumerate() {
        if child.parent == Some(g)
            && let Some(cf) = frame_of(layers, mains, c)
        {
            f = [f[0].min(cf[0]), f[1].min(cf[1]), f[2].max(cf[2]), f[3].max(cf[3])];
        }
    }
    let title = title_room(group);
    let mut frame = [f[0] - GROUP_PAD, f[1] - GROUP_PAD, f[2] + GROUP_PAD, f[3] + GROUP_PAD];
    match layers.title_side {
        TitleSide::MainLow => frame[0] -= title,
        TitleSide::MainHigh => frame[2] += title,
        TitleSide::CrossLow => frame[1] -= title,
    }
    // As wide as its title.
    let wide = group.title.0 + 2.0 * GROUP_PAD;
    let (across, along) = if layers.title_side == TitleSide::CrossLow { (frame[2] - frame[0], 0) } else { (frame[3] - frame[1], 1) };
    if across < wide {
        let grow = (wide - across) / 2.0;
        if along == 0 {
            frame[0] -= grow;
            frame[2] += grow;
        } else {
            frame[1] -= grow;
            frame[3] += grow;
        }
    }
    Some(frame)
}

/// Makes each group's frame hold only its own: the groups inside a group packed first, then each
/// group taken whole, as one block, with the items beside it. Then keeps the frames.
fn clear_groups(layers: &mut Layers, mains: &[f32]) {
    if layers.groups.is_empty() {
        return;
    }
    pack(layers, mains, None);
    for g in 0..layers.groups.len() {
        if let Some(frame) = frame_of(layers, mains, g)
            && let Some(group) = layers.groups.get_mut(g)
        {
            group.frame = frame;
        }
    }
}

/// What [`pack`] moves across the flow: a group's frame (and all that is in it), or an item.
struct Block {
    /// Along the flow, and across it, low and high.
    main: (f32, f32),
    cross: (f32, f32),
    group: Option<usize>,
    item: Option<usize>,
    /// A stand-in carrying no label: an arrow passing.
    thin: bool,
}

/// Packs what is directly in `parent` (the drawing, for `None`): the groups in it, each packed inside
/// first and then moved whole, and its own items. Taken across the flow in order, each block moves
/// on past any before it that it meets along the flow, so none overlaps another and nothing keeps
/// moving.
fn pack(layers: &mut Layers, mains: &[f32], parent: Option<usize>) {
    let children: Vec<usize> = layers.groups.iter().enumerate().filter(|(_, g)| g.parent == parent).map(|(c, _)| c).collect();
    for &c in &children {
        pack(layers, mains, Some(c));
    }
    let mut blocks: Vec<Block> = Vec::new();
    for &c in &children {
        if let Some(f) = frame_of(layers, mains, c) {
            blocks.push(Block { main: (f[0], f[2]), cross: (f[1], f[3]), group: Some(c), item: None, thin: false });
        }
    }
    for (i, item) in layers.items.iter().enumerate().filter(|(_, it)| it.groups.last().copied() == parent) {
        let main = mains.get(item.rank).copied().unwrap_or(0.0);
        blocks.push(Block {
            main: (main - item.size.main / 2.0, main + item.size.main / 2.0),
            cross: (item.cross - item.size.cross / 2.0, item.cross + item.size.cross / 2.0 + item.room),
            group: None,
            item: Some(i),
            thin: item.stand_in && item.size.main <= 0.0,
        });
    }
    let mut placed: Vec<Block> = Vec::with_capacity(blocks.len());
    for mut block in in_rank_order(layers, blocks) {
        let mut low = block.cross.0;
        for p in placed.iter().filter(|p| p.main.0 < block.main.1 - 0.5 && block.main.0 < p.main.1 - 0.5) {
            let clear = match (p.thin || block.thin, p.group.is_some() || block.group.is_some()) {
                (true, _) => PASS_GAP,
                (false, true) => NODE_GAP / 2.0,
                (false, false) => NODE_GAP,
            };
            low = low.max(p.cross.1 + clear);
        }
        let shift = low - block.cross.0;
        if shift > 0.0 {
            for (i, item) in layers.items.iter_mut().enumerate() {
                let moves = match block.group {
                    Some(g) => item.groups.contains(&g),
                    None => block.item == Some(i),
                };
                if moves {
                    item.cross += shift;
                }
            }
            block.cross = (block.cross.0 + shift, block.cross.1 + shift);
        }
        placed.push(block);
    }
}

/// `blocks` in the order they come across the flow: as the ranks have them where they share one (a
/// node after a group's in its rank comes after the group), else by their middles.
fn in_rank_order(layers: &Layers, blocks: Vec<Block>) -> Vec<Block> {
    let n = blocks.len();
    let block_of = |item: usize| {
        blocks.iter().position(|b| match b.group {
            Some(g) => layers.items.get(item).is_some_and(|it| it.groups.contains(&g)),
            None => b.item == Some(item),
        })
    };
    // Which blocks come before which, from each rank's order.
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut waiting = vec![0usize; n];
    for rank in &layers.ranks {
        let mut seq: Vec<usize> = rank.iter().filter_map(|&i| block_of(i)).collect();
        seq.dedup();
        for pair in seq.windows(2) {
            if let [a, b] = *pair
                && a != b
                && let Some(list) = before.get_mut(a)
                && !list.contains(&b)
            {
                list.push(b);
                if let Some(w) = waiting.get_mut(b) {
                    *w += 1;
                }
            }
        }
    }
    let middle = |b: usize| blocks.get(b).map_or(0.0, |b| b.cross.0 + b.cross.1);
    let mut done = vec![false; n];
    let mut order = Vec::with_capacity(n);
    for _ in 0..n {
        // The leftmost block nothing still holds back; where the ranks disagree (a loop of
        // befores), the leftmost of the rest.
        let free = (0..n).filter(|&b| done.get(b) == Some(&false) && waiting.get(b) == Some(&0)).min_by(|&a, &b| middle(a).total_cmp(&middle(b)));
        let Some(next) = free.or_else(|| (0..n).filter(|&b| done.get(b) == Some(&false)).min_by(|&a, &b| middle(a).total_cmp(&middle(b)))) else {
            break;
        };
        if let Some(d) = done.get_mut(next) {
            *d = true;
        }
        order.push(next);
        for &b in before.get(next).map(Vec::as_slice).unwrap_or_default() {
            if let Some(w) = waiting.get_mut(b) {
                *w = w.saturating_sub(1);
            }
        }
    }
    let mut slots: Vec<Option<Block>> = blocks.into_iter().map(Some).collect();
    order.into_iter().filter_map(|b| slots.get_mut(b).and_then(Option::take)).collect()
}

/// An arrow's route in (main, cross) points, and its label's centre.
struct Route {
    points: Vec<At>,
    label: Option<At>,
    /// The stretch along the flow its label can move along, on a straight run of the arrow.
    slide: Option<(f32, f32)>,
}

/// Where on its side of `item` the `k`th of `n` arrows meets it, `k` counted across the flow.
fn port(item: &Item, k: usize, n: usize) -> f32 {
    if !item.spreads || n < 2 {
        return item.cross;
    }
    let step = (item.size.cross * 0.6 / (n - 1) as f32).min(18.0);
    item.cross + (k as f32 - (n - 1) as f32 / 2.0) * step
}

/// The port of arrow `i` on `item`: leaving it (`out`) or arriving, its place among the item's
/// arrows on that side set by where they come from or go.
fn port_of(layers: &Layers, item: usize, i: usize, out: bool) -> f32 {
    let mut ends: Vec<(f32, usize)> = Vec::new();
    for (j, arrow) in layers.arrows.iter().enumerate().filter(|(_, a)| !a.back && !a.looped) {
        let next = if out {
            (arrow.path.first() == Some(&item)).then(|| arrow.path.get(1)).flatten()
        } else {
            (arrow.path.last() == Some(&item)).then(|| arrow.path.iter().rev().nth(1)).flatten()
        };
        if let Some(cross) = next.and_then(|&n| layers.items.get(n)).map(|n| n.cross) {
            ends.push((cross, j));
        }
    }
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    let k = ends.iter().position(|e| e.1 == i).unwrap_or(0);
    layers.items.get(item).map_or(0.0, |it| port(it, k, ends.len()))
}

/// Where arrow `i`, going with the flow, meets each item of its path: where it leaves its start,
/// each stand-in it passes and where it comes into its end. Empty for an arrow going back or to its
/// own node.
fn stops(layers: &Layers, mains: &[f32], i: usize) -> Vec<At> {
    let Some(arrow) = layers.arrows.get(i).filter(|a| !a.back && !a.looped) else { return Vec::new() };
    let main_of = |item: usize| layers.items.get(item).and_then(|it| mains.get(it.rank)).copied().unwrap_or(0.0);
    let half = |item: usize| layers.items.get(item).map_or(0.0, |it| it.size.main / 2.0);
    let (Some(&first), Some(&last)) = (arrow.path.first(), arrow.path.last()) else { return Vec::new() };
    let start = at(main_of(first) + half(first), port_of(layers, first, i, true));
    let mut end = at(main_of(last) - half(last), port_of(layers, last, i, false));
    // A last bend smaller than a corner reads as a kink: the arrow comes in straight, still on the box.
    // Into a shape taking its arrows at one point, others coming in too, it meets them there.
    let alone = || layers.arrows.iter().filter(|a| !a.back && !a.looped && a.path.last() == Some(&last)).count() < 2;
    if let Some(target) = layers.items.get(last)
        && arrow.path.len() == 2
        && (start.cross - end.cross).abs() < 8.0
        && (start.cross - target.cross).abs() < target.size.cross / 2.0 - 4.0
        && (target.spreads || alone())
    {
        end.cross = start.cross;
    }
    let mut points = vec![start];
    for &d in arrow.path.iter().skip(1).take(arrow.path.len().saturating_sub(2)) {
        let Some(item) = layers.items.get(d) else { return Vec::new() };
        let before = points.last().map_or(start.cross, |p| p.cross);
        // A stand-in is this arrow's alone: one nearly in line with the arrow so far takes its line,
        // rather than a kink smaller than a corner ([`straighten`] lined up the rest).
        let cross = if (item.cross - before).abs() < PASS_GAP - 2.0 { before } else { item.cross };
        points.push(at(main_of(d), cross));
    }
    points.push(end);
    points
}

/// The points of arrow `i`, with its label's centre; `lanes` counts the lanes taken by arrows going
/// back, and `tracks` has where some stretches between two ranks turn ([`channels`]).
fn route(layers: &Layers, mains: &[f32], i: usize, lanes: &mut usize, labels: &[(usize, [f32; 4])], tracks: &HashMap<(usize, usize), f32>) -> Route {
    let Some(arrow) = layers.arrows.get(i) else { return Route { points: Vec::new(), label: None, slide: None } };
    if arrow.looped {
        return loop_route(layers, mains, arrow);
    }
    if arrow.back {
        return back_route(layers, mains, i, lanes);
    }
    let all = stops(layers, mains, i);
    let (Some(&first), Some(&last), Some((&start, stops))) = (arrow.path.first(), arrow.path.last(), all.split_first()) else {
        return Route { points: Vec::new(), label: None, slide: None };
    };
    let (outs, out_k) = fan(layers, first, i, true);
    let (ins, in_k) = fan(layers, last, i, false);
    let others: Vec<[f32; 4]> = labels.iter().filter(|(j, _)| *j != i).map(|(_, b)| *b).collect();
    let last_stop = stops.len().saturating_sub(1);
    let mut points = vec![start];
    let mut label = None;
    let mut slide = None;
    for (n, &stop) in stops.iter().enumerate() {
        let from = points.last().copied().unwrap_or(start);
        if n < last_stop && arrow.label.is_some() && arrow.label_at.is_some() && arrow.path.get(n + 1) == arrow.label_at.as_ref() {
            label = Some(stop);
        }
        let labelled = if n == 0 && arrow.label_at.is_none() { arrow.label } else { None };
        let ends = (arrow.path.get(n).copied().unwrap_or(first), arrow.path.get(n + 1).copied().unwrap_or(last));
        // Into and out of a stand-in carrying a label the arrow comes straight, bending away from it.
        let to_label = arrow.label_at.is_some() && arrow.path.get(n + 1) == arrow.label_at.as_ref();
        let from_label = arrow.label_at.is_some() && arrow.path.get(n) == arrow.label_at.as_ref();
        let bend = match (labelled, n == 0, n == last_stop) {
            (Some(_), _, _) if ins > 1 && outs < 2 => Bend::End(staggered(in_k)),
            (Some(_), _, _) => Bend::Start(staggered(out_k)),
            (None, _, true) if ins > 1 => Bend::End(staggered(in_k)),
            (None, true, _) if outs > 1 => Bend::Start(staggered(out_k)),
            _ if to_label => Bend::Start(JOG),
            _ if from_label => Bend::End(JOG),
            _ => Bend::Middle,
        };
        let wanted = match tracks.get(&(i, n)) {
            Some(&track) => track,
            None => {
                // It bends before the frame of a group it comes into across the group's title (or
                // after one it leaves that way), not in the title's band.
                let (lo, hi) = clear_of_titles(layers, ends, (from.main, stop.main));
                turn_of(at(lo, from.cross), at(hi, stop.cross), bend)
            }
        };
        let turn = clear_turn(layers, mains, ends, (from, stop), wanted, &others);
        let (segment, run) = elbow(from, stop, bend, turn);
        points.extend(segment);
        if labelled.is_some() {
            // In the middle of the run, or of its part outside the frames it passes.
            let (mut lo, mut hi) = (run.from, run.to);
            if let Some((free_lo, free_hi)) = arrow.path.get(1).and_then(|&next| free_stretch(layers, mains, first, next))
                && free_lo.max(lo) < free_hi.min(hi)
            {
                (lo, hi) = (free_lo.max(lo), free_hi.min(hi));
            }
            label = Some(at((lo + hi) / 2.0, run.cross));
            slide = Some((lo, hi));
        }
    }
    Route { points, label, slide }
}

/// Whether the arrow through stand-in `s` can pass at `cross` instead, running on straight: it is a
/// plain stand-in (not carrying a label), and nothing else in its rank, and no frame of a group it
/// isn't in, is that near.
fn clear_line(layers: &Layers, mains: &[f32], s: usize, cross: f32) -> bool {
    let Some(item) = layers.items.get(s) else { return false };
    if item.size.main > 0.0 {
        return false;
    }
    let Some(rank) = layers.ranks.get(item.rank) else { return false };
    let free_of_items = rank.iter().filter(|&&o| o != s).filter_map(|&o| layers.items.get(o)).all(|o| {
        let (lo, hi) = (o.cross - o.size.cross / 2.0 - PASS_GAP, o.cross + o.size.cross / 2.0 + o.room + PASS_GAP);
        cross <= lo || cross >= hi
    });
    let main = mains.get(item.rank).copied().unwrap_or(0.0);
    let free_of_frames = layers.groups.iter().enumerate().filter(|(g, _)| !item.groups.contains(g)).all(|(_, g)| {
        let f = g.frame;
        main < f[0] || main > f[2] || cross <= f[1] - PASS_GAP || cross >= f[3] + PASS_GAP
    });
    // Inside the frames it is in, still.
    let inside_own = item.groups.iter().filter_map(|g| layers.groups.get(*g)).all(|g| cross > g.frame[1] && cross < g.frame[3]);
    free_of_items && free_of_frames && inside_own
}

/// Runs each arrow crossing ranks as straight as it can through its stand-ins, bending only where
/// something is in the way: each stand-in takes, of the places it could pass ([`free_at`]), the one
/// that gives the arrow the fewest bends from its start to its end, then the shortest stretches
/// across the flow, then the nearest to where lining up put it. A stand-in carrying a label stays.
fn straighten(layers: &mut Layers, mains: &[f32]) {
    for i in 0..layers.arrows.len() {
        let Some(arrow) = layers.arrows.get(i).filter(|a| !a.back && !a.looped && a.path.len() > 2) else { continue };
        let (Some(&first), Some(&last)) = (arrow.path.first(), arrow.path.last()) else { continue };
        let inner: Vec<usize> = arrow.path.iter().skip(1).take(arrow.path.len() - 2).copied().collect();
        let ends = (port_of(layers, first, i, true), port_of(layers, last, i, false));
        let Some(places) = straight_places(layers, mains, &inner, ends) else { continue };
        for (&s, cross) in inner.iter().zip(places) {
            if let Some(item) = layers.items.get_mut(s) {
                item.cross = cross;
            }
        }
    }
}

/// The places across the flow [`straighten`] picks for `inner`, an arrow's stand-ins in order, the
/// arrow leaving its start and coming into its end at `ends`: by dynamic programming over the
/// stand-ins, each place costing a bend from the one before unless in line with it.
fn straight_places(layers: &Layers, mains: &[f32], inner: &[usize], (start, end): (f32, f32)) -> Option<Vec<f32>> {
    let now: Vec<f32> = inner.iter().map(|&s| layers.items.get(s).map(|it| it.cross)).collect::<Option<_>>()?;
    // Where a stand-in may go: where it is, in line with either end, or just clear of something.
    let mut xs: Vec<f32> = now.clone();
    xs.extend([start, end]);
    for &s in inner {
        xs.extend(edges_near(layers, mains, s));
    }
    xs.retain(|x| x.is_finite());
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    if xs.is_empty() || xs.len() * inner.len() > 100_000 {
        return None;
    }
    let jog = |a: f32, b: f32| if (a - b).abs() < 0.5 { 0.0 } else { BEND_COST + (a - b).abs() };
    let mut costs: Vec<Vec<f32>> = Vec::with_capacity(inner.len());
    for (&s, &here) in inner.iter().zip(&now) {
        let bands = layers.items.get(s).map(|it| label_bands(layers, it.rank)).unwrap_or_default();
        // From the place before: in line (the same place) at no cost, else a bend and the way across.
        let into: Vec<f32> = match costs.last() {
            // A bend as it leaves its start costs a hair more: of two ways as short, it leaves its
            // node straight and bends nearer the next, where arrows meeting at a node bend.
            None => xs.iter().map(|&x| jog(start, x) + if (x - start).abs() < 0.5 { 0.0 } else { 0.5 }).collect(),
            Some(prev) => {
                let mut across = prev.clone();
                for c in 1..xs.len() {
                    if let (Some(&a), Some(&x0), Some(&x1)) = (across.get(c - 1), xs.get(c - 1), xs.get(c))
                        && let Some(v) = across.get_mut(c)
                    {
                        *v = v.min(a + x1 - x0);
                    }
                }
                for c in (0..xs.len().saturating_sub(1)).rev() {
                    if let (Some(&b), Some(&x0), Some(&x1)) = (across.get(c + 1), xs.get(c), xs.get(c + 1))
                        && let Some(v) = across.get_mut(c)
                    {
                        *v = v.min(b + x1 - x0);
                    }
                }
                prev.iter().zip(&across).map(|(&same, &bent)| same.min(BEND_COST + bent)).collect()
            }
        };
        let row = xs
            .iter()
            .zip(into)
            .map(|(&x, cost)| {
                let free = (x - here).abs() < 0.5 || free_at(layers, mains, (s, here), x, &bands);
                if free { cost + (x - here).abs() * 0.001 } else { f32::INFINITY }
            })
            .collect();
        costs.push(row);
    }
    // The cheapest place of the last stand-in, with the way into the end, then back to the first.
    let last = costs.last()?;
    let mut c = (0..xs.len()).filter(|&c| last.get(c).is_some_and(|v| v.is_finite())).min_by(|&a, &b| {
        let total = |c: usize| last.get(c).copied().unwrap_or(f32::INFINITY) + xs.get(c).map_or(0.0, |&x| jog(x, end));
        total(a).total_cmp(&total(b))
    })?;
    let mut picked = vec![*xs.get(c)?];
    for row in costs.iter().rev().skip(1) {
        let (next, x) = (c, *xs.get(c)?);
        let step = |c0: usize| {
            row.get(c0).copied().unwrap_or(f32::INFINITY) + if c0 == next { 0.0 } else { BEND_COST + xs.get(c0).map_or(0.0, |&x0| (x0 - x).abs()) }
        };
        c = (0..xs.len()).min_by(|&a, &b| step(a).total_cmp(&step(b)))?;
        picked.push(*xs.get(c)?);
    }
    picked.reverse();
    Some(picked)
}

/// Whether stand-in `s`, now at `here`, could pass at `cross` instead: clear of what is in its rank
/// ([`clear_line`]), on the same side as now of its rank's nodes and of the frames there of groups it
/// isn't in (passing a node on its other side, it would cross the node's arrows), and clear of
/// `labels`, those over and under the nodes of its rank and of the ranks next to it ([`label_bands`]),
/// which sit across the gaps it runs through.
fn free_at(layers: &Layers, mains: &[f32], (s, here): (usize, f32), cross: f32, labels: &[(f32, f32)]) -> bool {
    if !clear_line(layers, mains, s, cross) {
        return false;
    }
    let Some(item) = layers.items.get(s) else { return false };
    let Some(rank) = layers.ranks.get(item.rank) else { return false };
    let nodes = rank
        .iter()
        .filter(|&&o| o != s)
        .filter_map(|&o| layers.items.get(o))
        .filter(|o| !o.stand_in || o.size.main > 0.0)
        .all(|o| (o.cross < here) == (o.cross < cross));
    let main = mains.get(item.rank).copied().unwrap_or(0.0);
    let frames = layers
        .groups
        .iter()
        .enumerate()
        .filter(|(g, group)| !item.groups.contains(g) && main >= group.frame[0] && main <= group.frame[2])
        .all(|(_, group)| (group.frame[1] < here) == (group.frame[1] < cross));
    let clear_of_labels = labels.iter().all(|&(lo, hi)| cross <= lo || cross >= hi);
    nodes && frames && clear_of_labels
}

/// Across the flow, the labels over and under the nodes of rank `r` and of the ranks next to it,
/// with the room kept round a label: those an arrow through rank `r` passes, going on along the flow.
fn label_bands(layers: &Layers, r: usize) -> Vec<(f32, f32)> {
    let sides = [(r.checked_sub(1), 1usize), (Some(r), 0), (Some(r), 1), (r.checked_add(1), 0)];
    let mut bands = Vec::new();
    for (rank, side) in sides {
        let Some(rank) = rank.and_then(|r| layers.ranks.get(r)) else { continue };
        for o in rank.iter().filter_map(|&o| layers.items.get(o)) {
            let reach = o.reach.get(side).copied().unwrap_or(0.0);
            if reach > 0.0 {
                bands.push((o.cross - reach - LABEL_CLEAR, o.cross + reach + LABEL_CLEAR));
            }
        }
    }
    bands
}

/// The places just clear of whatever stand-in `s` must keep clear of in its rank (its neighbours, the
/// frames there, the labels it passes), where [`free_at`] changes.
fn edges_near(layers: &Layers, mains: &[f32], s: usize) -> Vec<f32> {
    // A hair further out, against rounding.
    const HAIR: f32 = 0.01;
    let Some(item) = layers.items.get(s) else { return Vec::new() };
    let mut out = Vec::new();
    for o in layers.ranks.get(item.rank).into_iter().flatten().filter(|&&o| o != s).filter_map(|&o| layers.items.get(o)) {
        out.push(o.cross - o.size.cross / 2.0 - PASS_GAP - HAIR);
        out.push(o.cross + o.size.cross / 2.0 + o.room + PASS_GAP + HAIR);
    }
    let main = mains.get(item.rank).copied().unwrap_or(0.0);
    for (g, group) in layers.groups.iter().enumerate() {
        let f = group.frame;
        if main < f[0] || main > f[2] {
            continue;
        }
        if item.groups.contains(&g) {
            out.extend([f[1] + PASS_GAP, f[3] - PASS_GAP]);
        } else {
            out.extend([f[1] - PASS_GAP - HAIR, f[3] + PASS_GAP + HAIR]);
        }
    }
    for (lo, hi) in label_bands(layers, item.rank) {
        out.extend([lo - HAIR, hi + HAIR]);
    }
    out
}

/// The labels of `routes`, by arrow, as boxes (along, across, along, across) with the room kept round
/// a label.
fn label_boxes(layers: &Layers, routes: &[Route]) -> Vec<(usize, [f32; 4])> {
    routes
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let (at, size) = (r.label?, layers.arrows.get(i)?.label?);
            let (m, c) = (size.main / 2.0 + LABEL_CLEAR, size.cross / 2.0 + LABEL_CLEAR);
            Some((i, [at.main - m, at.cross - c, at.main + m, at.cross + c]))
        })
        .collect()
}

/// Each label another arrow runs through moved along its own arrow's straight run to the nearest
/// place none does, if there is one (an arrow bending round a group's frame crossed the label of a
/// straight arrow beside it).
fn slide_labels(layers: &Layers, routes: &mut [Route]) {
    for i in 0..routes.len() {
        let Some((label, (lo, hi))) = routes.get(i).and_then(|r| Some((r.label?, r.slide?))) else { continue };
        let Some(size) = layers.arrows.get(i).and_then(|a| a.label) else { continue };
        let others: Vec<&Route> = routes.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, r)| r).collect();
        let crossed = |main: f32| {
            let (m, c) = (size.main / 2.0 + LABEL_CLEAR, size.cross / 2.0 + LABEL_CLEAR);
            let b = [main - m, label.cross - c, main + m, label.cross + c];
            others.iter().flat_map(|r| r.points.windows(2)).any(|w| match w {
                [p, q] => p.main.min(q.main) < b[2] && p.main.max(q.main) > b[0] && p.cross.min(q.cross) < b[3] && p.cross.max(q.cross) > b[1],
                _ => false,
            })
        };
        if !crossed(label.main) {
            continue;
        }
        let (from, to) = (lo + size.main / 2.0 + LABEL_MARGIN / 2.0, hi - size.main / 2.0 - LABEL_MARGIN / 2.0);
        let steps = ((to - from) / 2.0).max(0.0) as usize;
        let best = (0..=steps)
            .map(|k| (from + 2.0 * k as f32).min(to))
            .filter(|&p| !crossed(p))
            .min_by(|a, b| (a - label.main).abs().total_cmp(&(b - label.main).abs()));
        if let (Some(p), Some(route)) = (best, routes.get_mut(i)) {
            route.label = Some(at(p, label.cross));
        }
    }
}

/// An arrow from a node to itself: out of its side across the flow, round, and back in, its label
/// on the far stretch (as other labels sit on their arrows), the loop far enough out for the label
/// to clear the node.
fn loop_route(layers: &Layers, mains: &[f32], arrow: &Arrow) -> Route {
    let Some(item) = arrow.path.first().and_then(|&i| layers.items.get(i)) else { return Route { points: Vec::new(), label: None, slide: None } };
    let main = mains.get(item.rank).copied().unwrap_or(0.0);
    let side = item.cross + item.size.cross / 2.0;
    let half = loop_half(item);
    let out = side + loop_out(arrow.label);
    let points = vec![at(main - half, side), at(main - half, out), at(main + half, out), at(main + half, side)];
    Route { points, label: arrow.label.map(|_| at(main, out)), slide: None }
}

/// How far apart an arrow to its own node leaves and comes back, either side of the node's middle.
fn loop_half(item: &Item) -> f32 {
    LOOP_HALF.min(item.size.main / 2.0 - 6.0).max(4.0)
}

/// How far an arrow to its own node goes out of it: with a label, far enough for the label to sit
/// on the far stretch clear of the node.
fn loop_out(label: Option<At>) -> f32 {
    label.map_or(LOOP_OUT, |l| LOOP_OUT.max(l.cross / 2.0 + LOOP_LABEL_GAP))
}

/// How far either side of an item's middle the arrow looping out of its far side (and the label on
/// it) reaches along the flow, if one does.
fn looped_reach(layers: &Layers, item: usize) -> Option<f32> {
    let it = layers.items.get(item)?;
    let arrow = layers.arrows.iter().find(|a| a.looped && a.path.first() == Some(&item))?;
    Some(loop_half(it).max(arrow.label.map_or(0.0, |l| l.main / 2.0 + LABEL_CLEAR)))
}

/// Where along the flow an arrow goes into (or out of) the far side of `item`, whose middle is at
/// `main`, clear of an arrow looping out of that side: past the loop on the side `after` names
/// (below it, along the flow), else before it; `None` when the side has no room beside the loop.
fn beside_loop(layers: &Layers, item: usize, main: f32, after: bool) -> Option<f32> {
    let Some(reach) = looped_reach(layers, item) else { return Some(main) };
    let it = layers.items.get(item)?;
    let edge = it.size.main / 2.0 - 4.0;
    let off = reach + LOOP_CLEAR;
    (off <= edge).then_some(if after { main + off } else { main - off })
}

/// An arrow from or to a group cut where it leaves the frame of the one and enters that of the other.
fn cut(route: &mut Route, layers: &Layers, groups: [Option<usize>; 2]) {
    let [from, to] = groups.map(|g| g.and_then(|g| layers.groups.get(g)).map(|g| g.frame));
    if let Some(frame) = from {
        route.points = out_of(&route.points, frame);
    }
    if let Some(frame) = to {
        let mut back: Vec<At> = route.points.iter().rev().copied().collect();
        back = out_of(&back, frame);
        back.reverse();
        route.points = back;
    }
}

/// `points` from where they leave `frame` (main and cross, low and high), as they are if they
/// don't start inside it.
fn out_of(points: &[At], frame: [f32; 4]) -> Vec<At> {
    let [m0, c0, m1, c1] = frame;
    let inside = |p: &At| p.main > m0 + 0.5 && p.main < m1 - 0.5 && p.cross > c0 + 0.5 && p.cross < c1 - 0.5;
    let Some(k) = points.iter().position(|p| !inside(p)).filter(|&k| k > 0) else { return points.to_vec() };
    let (Some(a), Some(b)) = (points.get(k - 1), points.get(k)) else { return points.to_vec() };
    // The segments run along or across the flow: where this one meets the frame.
    let edge = if (a.main - b.main).abs() < 0.01 {
        at(a.main, if b.cross > a.cross { c1 } else { c0 })
    } else {
        at(if b.main > a.main { m1 } else { m0 }, a.cross)
    };
    let mut out = vec![edge];
    out.extend(points.iter().skip(k).copied().filter(|p| (p.main - edge.main).abs() > 0.01 || (p.cross - edge.cross).abs() > 0.01));
    if out.len() < 2 { points.to_vec() } else { out }
}

/// How far from its node the `k`th arrow of a fan bends.
fn staggered(k: usize) -> f32 {
    JOG + STAGGER * k.min(STAGGER_MAX) as f32
}

/// How many arrows leave `item` (`out`) or arrive at it, and arrow `i`'s place among them: the
/// arrow going furthest across the flow first, as it bends nearest the node and so crosses none
/// of the others.
fn fan(layers: &Layers, item: usize, i: usize, out: bool) -> (usize, usize) {
    let mut reach: Vec<(f32, usize)> = Vec::new();
    for (j, arrow) in layers.arrows.iter().enumerate().filter(|(_, a)| !a.back && !a.looped) {
        let other = if out {
            (arrow.path.first() == Some(&item)).then(|| arrow.path.get(1)).flatten()
        } else {
            (arrow.path.last() == Some(&item)).then(|| arrow.path.iter().rev().nth(1)).flatten()
        };
        if let Some(cross) = other.and_then(|&o| layers.items.get(o)).map(|o| o.cross) {
            let here = port_of(layers, item, j, out);
            reach.push(((cross - here).abs(), j));
        }
    }
    reach.sort_by(|a, b| b.0.total_cmp(&a.0));
    (reach.len(), reach.iter().position(|r| r.1 == i).unwrap_or(0))
}

/// Where an arrow between two ranks bends: this far after its start, this far before its end, or
/// halfway.
#[derive(Clone, Copy, PartialEq)]
enum Bend {
    Start(f32),
    End(f32),
    Middle,
}

/// A straight run of an arrow along the flow: from and to along it, at this place across it.
#[derive(Clone, Copy)]
struct Run {
    from: f32,
    to: f32,
    cross: f32,
}

/// Where along the flow a segment from `a` to `b` bends.
fn turn_of(a: At, b: At, bend: Bend) -> f32 {
    let room = (b.main - a.main).max(0.0);
    match bend {
        Bend::Start(d) => a.main + d.min(room / 2.0),
        Bend::End(d) => b.main - d.min(room / 2.0),
        Bend::Middle => (a.main + b.main) / 2.0,
    }
}

/// Where a segment from `a` to `b` (between items `ends`) bends, moved off `turn` when the stretch
/// across the flow there would cut through the frame of a group neither end is in or a node of
/// either end's rank (an arrow leaving a node beside a wider group went down through the group), or
/// when the segment would run through one of `labels` (other arrows' labels, with the room round
/// them): to the nearest place along the flow between its ends clear of them all, else of the
/// frames and nodes alone, if there is one.
fn clear_turn(layers: &Layers, mains: &[f32], ends: (usize, usize), (a, b): (At, At), turn: f32, labels: &[[f32; 4]]) -> f32 {
    let (Some(ia), Some(ib)) = (layers.items.get(ends.0), layers.items.get(ends.1)) else { return turn };
    let (lo, hi) = (a.cross.min(b.cross) + 0.5, a.cross.max(b.cross) - 0.5);
    if hi <= lo {
        return turn;
    }
    let mut blocked: Vec<(f32, f32)> = Vec::new();
    for (g, group) in layers.groups.iter().enumerate() {
        let f = group.frame;
        if !ia.groups.contains(&g) && !ib.groups.contains(&g) && f[1] < hi && f[3] > lo {
            blocked.push((f[0] - PASS_GAP, f[2] + PASS_GAP));
        }
    }
    for item in [ia.rank, ib.rank].iter().filter_map(|r| layers.ranks.get(*r)).flatten().filter(|&&o| o != ends.0 && o != ends.1) {
        let Some(it) = layers.items.get(*item) else { continue };
        let (c0, c1) = span(it);
        let main = mains.get(it.rank).copied().unwrap_or(0.0);
        if (!it.stand_in || it.size.main > 0.0) && c0 < hi && c1 > lo {
            blocked.push((main - it.size.main / 2.0 - PASS_GAP, main + it.size.main / 2.0 + PASS_GAP));
        }
    }
    // The band of a group's title the segment comes into (or leaves) its frame across.
    let (free_lo, free_hi) = clear_of_titles(layers, ends, (a.main, b.main));
    if free_hi < b.main {
        blocked.push((free_hi - PASS_GAP, b.main));
    }
    if free_lo > a.main {
        blocked.push((a.main, free_lo + PASS_GAP));
    }
    let inside = |t: f32| blocked.iter().any(|&(b0, b1)| t > b0 && t < b1);
    // A label in the way: of the stretch across, of the run from `a` to the turn, or of the run on.
    let on_label = |t: f32| {
        labels.iter().any(|l| {
            let across = l[1] < hi && l[3] > lo && t > l[0] && t < l[2];
            let before = a.cross > l[1] && a.cross < l[3] && l[0] < t && l[2] > a.main;
            let after = b.cross > l[1] && b.cross < l[3] && l[0] < b.main && l[2] > t;
            across || before || after
        })
    };
    if !inside(turn) && !on_label(turn) {
        return turn;
    }
    let places: Vec<f32> = blocked
        .iter()
        .flat_map(|&(b0, b1)| [b0, b1])
        .chain(labels.iter().flat_map(|l| [l[0], l[2]]))
        .filter(|&t| t > a.main + 1.0 && t < b.main - 1.0 && !inside(t))
        .collect();
    let nearest = |ok: &dyn Fn(f32) -> bool| places.iter().copied().filter(|&t| ok(t)).min_by(|x, y| (x - turn).abs().total_cmp(&(y - turn).abs()));
    let clear = nearest(&|t| !on_label(t));
    if inside(turn) { clear.or_else(|| nearest(&|_| true)).unwrap_or(turn) } else { clear.unwrap_or(turn) }
}

/// Along the flow, where a segment from item `p` (at `a`) to item `q` (at `b`) may bend: up to the
/// frame of the outermost group with a title it comes into across the side the title is on (or from
/// the frame of one it leaves that way). Between that frame's side and the nodes is the title's
/// band: an arrow bending there ran across the title, drawn under it.
fn clear_of_titles(layers: &Layers, (p, q): (usize, usize), (a, b): (f32, f32)) -> (f32, f32) {
    let (Some(ip), Some(iq)) = (layers.items.get(p), layers.items.get(q)) else { return (a, b) };
    let frames = |of: &Item, not: &Item| -> Vec<[f32; 4]> {
        of.groups
            .iter()
            .filter(|g| !not.groups.contains(g))
            .filter_map(|g| layers.groups.get(*g))
            .filter(|group| group.title.1 > 0.0)
            .map(|group| group.frame)
            .collect()
    };
    match layers.title_side {
        TitleSide::MainLow => (a, frames(iq, ip).iter().map(|f| f[0]).filter(|&e| e > a + 1.0).fold(b, f32::min)),
        TitleSide::MainHigh => (frames(ip, iq).iter().map(|f| f[2]).filter(|&e| e < b - 1.0).fold(a, f32::max), b),
        TitleSide::CrossLow => (a, b),
    }
}

/// A stretch of an arrow from one rank to the next that turns across the flow: arrow `arrow`'s
/// `n`th, from `from` to `to`, between items `ends`.
struct Leg {
    arrow: usize,
    n: usize,
    from: At,
    to: At,
    ends: (usize, usize),
}

/// Stretches turning at one place along the flow, one line across it: those coming into one point
/// share it, or those leaving one. Across the flow the line runs from `lo` to `hi`, the stretches
/// coming to it from `starts` and going on from it at `ends`; along the flow it may be between
/// `min` and `max`.
struct Net {
    legs: Vec<usize>,
    lo: f32,
    hi: f32,
    starts: Vec<f32>,
    ends: Vec<f32>,
    min: f32,
    max: f32,
}

/// Where the arrows between two ranks turn across the flow, in each gap where none of them carries
/// a label (one that does keeps its turns as [`route`] puts them, the room for its label with them).
/// Each line across (a [`Net`]) takes a track along the flow, lines that would meet a track each,
/// [`TRACK_GAP`] apart: in the order that has the fewest stretches along the flow crossing them,
/// clear of the nodes (an arrowhead's room before one), past the frames of the groups the arrows
/// leave and before those they come into, and clear of whatever else they pass. A gap too narrow
/// for its tracks widens, the ranks after it moving on. By arrow and stretch.
fn channels(layers: &mut Layers, mains: &mut [f32]) -> HashMap<(usize, usize), f32> {
    let mut turns = HashMap::new();
    for r in 0..mains.len().saturating_sub(1) {
        let Some(legs) = gap_legs(layers, mains, r) else { continue };
        if legs.is_empty() {
            continue;
        }
        let mut nets = nets_of(&legs);
        let track = tracks_of(&nets);
        let count = track.iter().copied().max().map_or(0, |t| t + 1);
        net_bounds(layers, mains, r, &legs, &mut nets);
        let (_, need) = places(&nets, &track, count);
        if need > 0.5 && need.is_finite() {
            widen(layers, mains, r, need);
            net_bounds(layers, mains, r, &legs, &mut nets);
        }
        let (at, _) = places(&nets, &track, count);
        for (net, &t) in nets.iter().zip(&track) {
            let Some(&x) = at.get(t) else { continue };
            for leg in net.legs.iter().filter_map(|&l| legs.get(l)) {
                turns.insert((leg.arrow, leg.n), x);
            }
        }
    }
    turns
}

/// The stretches of arrows going with the flow from rank `r` to the next that turn there; `None`
/// when one there carries a label, or something else turns in the gap: an arrow going back round
/// an end there, or an arrow looping out of a node of either rank with a label that can reach into
/// the gap.
fn gap_legs(layers: &Layers, mains: &[f32], r: usize) -> Option<Vec<Leg>> {
    let rank_of = |item: Option<&usize>| item.and_then(|&i| layers.items.get(i)).map(|it| it.rank);
    let mut legs = Vec::new();
    for (i, arrow) in layers.arrows.iter().enumerate() {
        let (Some(k0), Some(k1)) = (rank_of(arrow.path.first()), rank_of(arrow.path.last())) else { continue };
        if arrow.looped {
            if arrow.label.is_some() && (k0 == r || k0 == r + 1) {
                return None;
            }
            continue;
        }
        if arrow.back {
            // Going up, it may turn just past its start or just before its end ([`back_route`]).
            if k0 > k1 && (k0 == r || k1 == r + 1) {
                return None;
            }
            continue;
        }
        if r < k0 || r >= k1 {
            continue;
        }
        let n = r - k0;
        let (Some(&p), Some(&q)) = (arrow.path.get(n), arrow.path.get(n + 1)) else { continue };
        let labelled =
            arrow.label.is_some() && if arrow.label_at.is_none() { n == 0 } else { arrow.label_at == Some(p) || arrow.label_at == Some(q) };
        if labelled {
            return None;
        }
        let points = stops(layers, mains, i);
        let (Some(&from), Some(&to)) = (points.get(n), points.get(n + 1)) else { continue };
        if (from.cross - to.cross).abs() >= 0.5 {
            legs.push(Leg { arrow: i, n, from, to, ends: (p, q) });
        }
    }
    Some(legs)
}

/// `legs` as lines across: those coming into one point together, then of the rest those leaving
/// one, each other alone.
fn nets_of(legs: &[Leg]) -> Vec<Net> {
    let mut taken = vec![false; legs.len()];
    let mut sets: Vec<Vec<usize>> = Vec::new();
    for into in [true, false] {
        let point = |leg: &Leg| if into { (leg.ends.1, leg.to.cross) } else { (leg.ends.0, leg.from.cross) };
        for (a, leg) in legs.iter().enumerate() {
            if taken.get(a).copied().unwrap_or(true) {
                continue;
            }
            let (item, cross) = point(leg);
            let same: Vec<usize> = legs
                .iter()
                .enumerate()
                .filter(|(b, other)| {
                    let (o_item, o_cross) = point(other);
                    !taken.get(*b).copied().unwrap_or(true) && o_item == item && (o_cross - cross).abs() < 0.5
                })
                .map(|(b, _)| b)
                .collect();
            if same.len() > 1 {
                for &b in &same {
                    if let Some(t) = taken.get_mut(b) {
                        *t = true;
                    }
                }
                sets.push(same);
            }
        }
    }
    sets.extend((0..legs.len()).filter(|&a| !taken.get(a).copied().unwrap_or(true)).map(|a| vec![a]));
    let distinct = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        v
    };
    sets.into_iter()
        .map(|set| {
            let of = || set.iter().filter_map(|&l| legs.get(l));
            let crosses = of().flat_map(|leg| [leg.from.cross, leg.to.cross]);
            Net {
                lo: crosses.clone().fold(f32::MAX, f32::min),
                hi: crosses.fold(f32::MIN, f32::max),
                starts: distinct(of().map(|leg| leg.from.cross).collect()),
                ends: distinct(of().map(|leg| leg.to.cross).collect()),
                min: f32::MIN,
                max: f32::MAX,
                legs: set,
            }
        })
        .collect()
}

/// Whether two lines across would meet on one track.
fn meet(a: &Net, b: &Net) -> bool {
    a.lo < b.hi + TRACK_GAP / 2.0 && b.lo < a.hi + TRACK_GAP / 2.0
}

/// How many stretches along the flow `a` turning before `b` keeps off the other's line across, less
/// the other way: `a`'s stretches coming in and `b`'s going on, across from the other's line, cross
/// it unless `a` turns first.
fn preference(a: &Net, b: &Net) -> i32 {
    let across = |crosses: &[f32], of: &Net| crosses.iter().filter(|&&c| c > of.lo - 0.5 && c < of.hi + 0.5).count() as i32;
    across(&a.starts, b) + across(&b.ends, a) - across(&a.ends, b) - across(&b.starts, a)
}

/// Each line's track, counted along the flow: in the order that most lines would have (by
/// [`preference`]), each on the first track past those before it that it would meet.
fn tracks_of(nets: &[Net]) -> Vec<usize> {
    let k = nets.len();
    let prefer: Vec<Vec<i32>> = nets
        .iter()
        .enumerate()
        .map(|(a, x)| nets.iter().enumerate().map(|(b, y)| if a != b && meet(x, y) { preference(x, y) } else { 0 }).collect())
        .collect();
    let pref = |a: usize, b: usize| prefer.get(a).and_then(|row| row.get(b)).copied().unwrap_or(0);
    let agreed = |order: &[usize]| -> i32 {
        order.iter().enumerate().flat_map(|(m, &a)| order.iter().skip(m + 1).map(move |&b| (a, b))).map(|(a, b)| pref(a, b)).sum()
    };
    let mut order: Vec<usize> = (0..k).collect();
    order.sort_by_key(|&a| std::cmp::Reverse((0..k).map(|b| pref(a, b)).sum::<i32>()));
    // Then each line moved to where it agrees best with the others, while that helps.
    if k <= 24 {
        for _ in 0..ORDER_PASSES {
            let mut moved = false;
            for a in 0..k {
                let Some(at) = order.iter().position(|&x| x == a) else { continue };
                let now = agreed(&order);
                let mut rest = order.clone();
                rest.remove(at);
                let mut best = (now, at);
                for p in 0..=rest.len() {
                    let mut tried = rest.clone();
                    tried.insert(p, a);
                    let score = agreed(&tried);
                    if score > best.0 {
                        best = (score, p);
                    }
                }
                if best.0 > now {
                    rest.insert(best.1, a);
                    order = rest;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    }
    let mut track = vec![0usize; k];
    for (m, &a) in order.iter().enumerate() {
        let t = order
            .iter()
            .take(m)
            .filter(|&&b| nets.get(a).zip(nets.get(b)).is_some_and(|(x, y)| meet(x, y)))
            .map(|&b| track.get(b).copied().unwrap_or(0) + 1)
            .max()
            .unwrap_or(0);
        if let Some(slot) = track.get_mut(a) {
            *slot = t;
        }
    }
    track
}

/// Along the flow, where each line between rank `r` and the next may turn: past its starts and
/// before its ends (an arrowhead's room before a node), past the frames of the groups it leaves
/// and before those it comes into, and clear of the nodes of the two ranks and the frames of other
/// groups its line across would pass.
fn net_bounds(layers: &Layers, mains: &[f32], r: usize, legs: &[Leg], nets: &mut [Net]) {
    let main_of = |it: &Item| mains.get(it.rank).copied().unwrap_or(0.0);
    let spans: Vec<Option<(usize, usize)>> = (0..layers.groups.len()).map(|g| rank_span(layers, g)).collect();
    let ends_by = |g: usize| spans.get(g).copied().flatten().is_some_and(|(_, last)| last <= r);
    let starts_after = |g: usize| spans.get(g).copied().flatten().is_some_and(|(first, _)| first > r);
    for net in nets.iter_mut() {
        let (mut min, mut max) = (f32::MIN, f32::MAX);
        let mut ends: Vec<usize> = Vec::new();
        for leg in net.legs.iter().filter_map(|&l| legs.get(l)) {
            let (Some(p), Some(q)) = (layers.items.get(leg.ends.0), layers.items.get(leg.ends.1)) else { continue };
            ends.extend([leg.ends.0, leg.ends.1]);
            min = min.max(main_of(p) + p.size.main / 2.0 + if p.stand_in { 0.0 } else { JOG });
            max = max.min(main_of(q) - q.size.main / 2.0 - if q.stand_in { 0.0 } else { JOG });
            for g in p.groups.iter().copied().filter(|g| !q.groups.contains(g) && ends_by(*g)) {
                if let Some(group) = layers.groups.get(g) {
                    min = min.max(group.frame[2] + TRACK_CLEAR);
                }
            }
            for g in q.groups.iter().copied().filter(|g| !p.groups.contains(g) && starts_after(*g)) {
                if let Some(group) = layers.groups.get(g) {
                    max = max.min(group.frame[0] - TRACK_CLEAR);
                }
            }
        }
        for k in [r, r + 1] {
            for it in layers.ranks.get(k).into_iter().flatten().filter(|o| !ends.contains(o)).filter_map(|&o| layers.items.get(o)) {
                let (c0, c1) = span(it);
                if (it.stand_in && it.size.main <= 0.0) || c0 >= net.hi || c1 <= net.lo {
                    continue;
                }
                if k == r {
                    min = min.max(main_of(it) + it.size.main / 2.0 + TRACK_CLEAR);
                } else {
                    max = max.min(main_of(it) - it.size.main / 2.0 - TRACK_CLEAR);
                }
            }
        }
        for (g, group) in layers.groups.iter().enumerate() {
            let f = group.frame;
            let joined = ends.iter().any(|&e| layers.items.get(e).is_some_and(|it| it.groups.contains(&g)));
            if joined || f[1] >= net.hi || f[3] <= net.lo {
                continue;
            }
            if ends_by(g) {
                min = min.max(f[2] + TRACK_CLEAR);
            } else if starts_after(g) {
                max = max.min(f[0] - TRACK_CLEAR);
            }
        }
        net.min = min;
        net.max = max;
    }
}

/// Where each of `count` tracks goes along the flow, [`TRACK_GAP`] apart within the bounds of the
/// lines on them and in the middle of the room they leave, and how much wider the gap must be for
/// them all to fit (0 when they do).
fn places(nets: &[Net], track: &[usize], count: usize) -> (Vec<f32>, f32) {
    let mut lo = vec![f32::MIN; count];
    let mut hi = vec![f32::MAX; count];
    for (net, &t) in nets.iter().zip(track) {
        if let (Some(l), Some(h)) = (lo.get_mut(t), hi.get_mut(t)) {
            *l = l.max(net.min);
            *h = h.min(net.max);
        }
    }
    let mut low: Vec<f32> = Vec::with_capacity(count);
    for &l in &lo {
        let after = low.last().map_or(f32::MIN, |p| p + TRACK_GAP);
        low.push(l.max(after));
    }
    let mut high = vec![0.0f32; count];
    let mut before = f32::MAX;
    for (h, slot) in hi.iter().zip(high.iter_mut()).rev() {
        *slot = h.min(before);
        before = *slot - TRACK_GAP;
    }
    let need = low.iter().zip(&high).map(|(l, h)| l - h).fold(0.0f32, f32::max);
    let slack = low.iter().zip(&high).map(|(l, h)| h - l).fold(f32::MAX, f32::min).max(0.0);
    (low.iter().map(|l| l + slack / 2.0).collect(), need)
}

/// Widens the gap after rank `r` by `by`, the ranks after it and the frames moving on.
fn widen(layers: &mut Layers, mains: &mut [f32], r: usize, by: f32) {
    for main in mains.iter_mut().skip(r + 1) {
        *main += by;
    }
    for g in 0..layers.groups.len() {
        if let Some(frame) = frame_of(layers, mains, g)
            && let Some(group) = layers.groups.get_mut(g)
        {
            group.frame = frame;
        }
    }
}

/// The points after `a` of a segment to `b`, bending once across the flow at `turn`, and its
/// longest straight run along the flow (where a label goes).
fn elbow(a: At, b: At, bend: Bend, turn: f32) -> (Vec<At>, Run) {
    if (a.cross - b.cross).abs() < 0.5 {
        return (vec![b], Run { from: a.main, to: b.main, cross: a.cross });
    }
    let run =
        if matches!(bend, Bend::End(_)) { Run { from: a.main, to: turn, cross: a.cross } } else { Run { from: turn, to: b.main, cross: b.cross } };
    (vec![at(turn, a.cross), at(turn, b.cross), b], run)
}

/// Along the flow, the stretch between `a` and the next item `b` of an arrow outside the frames of
/// the groups only one of them is in.
fn free_stretch(layers: &Layers, mains: &[f32], a: usize, b: usize) -> Option<(f32, f32)> {
    let (ia, ib) = (layers.items.get(a)?, layers.items.get(b)?);
    let mut lo = mains.get(ia.rank)? + ia.size.main / 2.0;
    let mut hi = mains.get(ib.rank)? - ib.size.main / 2.0;
    // A frame ending only beyond `b` (or starting before `a`) is left by its side instead.
    for g in ia.groups.iter().filter(|g| !ib.groups.contains(g)) {
        let end = layers.groups.get(*g)?.frame[2];
        if end < hi {
            lo = lo.max(end);
        }
    }
    for g in ib.groups.iter().filter(|g| !ia.groups.contains(g)) {
        let start = layers.groups.get(*g)?.frame[0];
        if start > lo {
            hi = hi.min(start);
        }
    }
    Some((lo, hi))
}

/// The innermost group both ends of `arrow` (going back) are in, when it can go round inside it:
/// in each rank it passes the group's last item across the flow is the group's own, not one in a
/// group inside it.
fn lane_group(layers: &Layers, arrow: &Arrow) -> Option<usize> {
    if !arrow.back || arrow.looped {
        return None;
    }
    let (a, b) = (layers.items.get(*arrow.path.first()?)?, layers.items.get(*arrow.path.last()?)?);
    let g = *shared(&a.groups, &b.groups).last()?;
    let own = |r: usize| last_in(layers, r, g).and_then(|m| layers.items.get(m)).is_some_and(|it| it.groups.last() == Some(&g));
    (a.rank.min(b.rank)..=a.rank.max(b.rank)).all(own).then_some(g)
}

/// The last item of `group` across the flow in rank `r`.
fn last_in(layers: &Layers, r: usize, group: usize) -> Option<usize> {
    layers.ranks.get(r)?.iter().rev().copied().find(|&i| layers.items.get(i).is_some_and(|it| !it.skeleton && it.groups.contains(&group)))
}

/// The ranks an arrow passes, from its lower end's to its higher end's.
fn ranks_passed(layers: &Layers, arrow: &Arrow) -> std::ops::RangeInclusive<usize> {
    let rank = |end: Option<&usize>| end.and_then(|&i| layers.items.get(i)).map_or(0, |it| it.rank);
    let (a, b) = (rank(arrow.path.first()), rank(arrow.path.last()));
    a.min(b)..=a.max(b)
}

/// Gives each arrow going back inside a group its group, and keeps room after the group's last item
/// in each rank its arrows going back pass: a lane each, with its label. The frame takes the room,
/// and whatever comes after the group across the flow moves on by it.
fn reserve_lanes(layers: &mut Layers) {
    let lanes: Vec<Option<usize>> = layers.arrows.iter().map(|a| lane_group(layers, a)).collect();
    let mut need: Vec<(usize, f32, Vec<usize>)> = Vec::new();
    for (arrow, lane) in layers.arrows.iter().zip(&lanes) {
        let Some(g) = *lane else { continue };
        let room = LANE_GAP + arrow.label.map_or(0.0, |l| l.cross);
        let ranks = ranks_passed(layers, arrow);
        match need.iter_mut().find(|n| n.0 == g) {
            Some(n) => {
                n.1 += room;
                n.2.extend(ranks);
            }
            None => need.push((g, room, ranks.collect())),
        }
    }
    for (g, room, mut ranks) in need {
        ranks.sort_unstable();
        ranks.dedup();
        for r in ranks {
            if let Some(it) = last_in(layers, r, g).and_then(|m| layers.items.get_mut(m)) {
                it.room += room;
                it.lane_room += room;
            }
        }
    }
    for (arrow, lane) in layers.arrows.iter_mut().zip(lanes) {
        arrow.lane = lane;
    }
}

/// Whether `inner` is a group inside `outer`, at any depth.
fn inside(layers: &Layers, inner: usize, outer: usize) -> bool {
    let mut at = layers.groups.get(inner).and_then(|g| g.parent);
    for _ in 0..layers.groups.len() {
        match at {
            Some(p) if p == outer => return true,
            Some(p) => at = layers.groups.get(p).and_then(|g| g.parent),
            None => return false,
        }
    }
    false
}

/// The lane of arrow `i` going back inside `group`: beyond the group's own items (their lanes'
/// room aside) and the frames of the groups inside it, in the ranks its arrows going back pass,
/// after the lanes of those of them before it.
fn group_lane(layers: &Layers, mains: &[f32], i: usize, group: usize) -> f32 {
    let mine: Vec<(usize, &Arrow)> = layers.arrows.iter().enumerate().filter(|(_, a)| a.lane == Some(group)).collect();
    let mut ranks: Vec<usize> = mine.iter().flat_map(|(_, a)| ranks_passed(layers, a)).collect();
    ranks.sort_unstable();
    ranks.dedup();
    let main = |r: Option<&usize>| r.and_then(|r| mains.get(*r)).copied().unwrap_or(0.0);
    let (main_lo, main_hi) = (main(ranks.first()), main(ranks.last()));
    let beyond = layers
        .items
        .iter()
        .filter(|it| it.groups.contains(&group) && (!it.stand_in || it.size.main > 0.0) && ranks.contains(&it.rank))
        .map(|it| it.cross + it.size.cross / 2.0 + it.room - it.lane_room)
        .chain(
            layers
                .groups
                .iter()
                .enumerate()
                .filter(|(c, g)| inside(layers, *c, group) && g.frame[2] >= main_lo && g.frame[0] <= main_hi)
                .map(|(_, g)| g.frame[3]),
        )
        .fold(f32::MIN, f32::max);
    let mut lane = beyond;
    for (j, a) in mine {
        let label = a.label.map_or(0.0, |l| l.cross);
        if j == i {
            return lane + LANE_GAP + label / 2.0;
        }
        lane += LANE_GAP + label;
    }
    lane + LANE_GAP
}

/// An arrow against the flow: out of the far side of its start, along a lane beyond every node and
/// group frame it passes (inside the group both its ends are in, beyond that group's own), and into
/// the far side of its end.
fn back_route(layers: &Layers, mains: &[f32], i: usize, lanes: &mut usize) -> Route {
    let Some(arrow) = layers.arrows.get(i) else { return Route { points: Vec::new(), label: None, slide: None } };
    let (Some(a), Some(b)) = (arrow.path.first().and_then(|&i| layers.items.get(i)), arrow.path.last().and_then(|&i| layers.items.get(i))) else {
        return Route { points: Vec::new(), label: None, slide: None };
    };
    let (lo, hi) = (a.rank.min(b.rank), a.rank.max(b.rank));
    let (ma, mb) = (mains.get(a.rank).copied().unwrap_or(0.0), mains.get(b.rank).copied().unwrap_or(0.0));
    let (main_lo, main_hi) = (ma.min(mb), ma.max(mb));
    let lane = match arrow.lane {
        Some(g) => group_lane(layers, mains, i, g),
        None => {
            let beyond = layers
                .items
                .iter()
                .filter(|it| it.rank >= lo && it.rank <= hi)
                .map(|it| it.cross + it.size.cross / 2.0 + it.room)
                .chain(layers.groups.iter().filter(|g| g.frame[2] >= main_lo && g.frame[0] <= main_hi).map(|g| g.frame[3]))
                .fold(f32::MIN, f32::max);
            *lanes += 1;
            beyond + LANE_GAP * *lanes as f32 + arrow.label.map_or(0.0, |l| l.cross / 2.0)
        }
    };
    let walled = |item: usize| match arrow.lane {
        Some(g) => walled_in(layers, mains, item, g),
        None => walled(layers, mains, item),
    };
    // Out of the far side of its start, or, with something beyond that side, out of its end side and
    // round; into the far side of its end, or with something beyond, into its start side.
    let up = a.rank > b.rank;
    let port = |it: &Item| it.cross + if it.spreads { it.size.cross * 0.3 } else { 0.0 };
    let mut points = Vec::with_capacity(6);
    // Out of and into the far side clear of an arrow looping out of it (past the loop towards the
    // other end); with no room beside the loop, as with something beyond.
    let (side_a, side_b) = match (arrow.path.first(), arrow.path.last()) {
        (Some(&i), Some(&j)) => (beside_loop(layers, i, ma, !up), beside_loop(layers, j, mb, up)),
        _ => (Some(ma), Some(mb)),
    };
    let from = match (arrow.path.first(), side_a) {
        (Some(&i), side) if up && (side.is_none() || walled(i)) => {
            let below = ma + a.size.main / 2.0;
            points.extend([at(below, port(a)), at(below + JOG, port(a))]);
            below + JOG
        }
        (_, side) => {
            let main = side.unwrap_or(ma);
            points.push(at(main, a.cross + a.size.cross / 2.0));
            main
        }
    };
    points.push(at(from, lane));
    let to = match (arrow.path.last(), side_b) {
        (Some(&i), side) if up && (side.is_none() || walled(i)) => {
            let above = mb - b.size.main / 2.0;
            points.extend([at(above - JOG, lane), at(above - JOG, port(b)), at(above, port(b))]);
            above - JOG
        }
        (_, side) => {
            let main = side.unwrap_or(mb);
            points.extend([at(main, lane), at(main, b.cross + b.size.cross / 2.0)]);
            main
        }
    };
    Route { points, label: arrow.label.map(|_| at((from + to) / 2.0, lane)), slide: None }
}

/// Whether anything of `group` is beyond `item` across the flow in its rank: another of its items,
/// or the frame of a group inside it that the item isn't in.
fn walled_in(layers: &Layers, mains: &[f32], item: usize, group: usize) -> bool {
    let Some(it) = layers.items.get(item) else { return false };
    let main = mains.get(it.rank).copied().unwrap_or(0.0);
    let far = it.cross + it.size.cross / 2.0;
    let rank = layers.ranks.get(it.rank).map(Vec::as_slice).unwrap_or_default();
    let others = rank
        .iter()
        .filter(|&&o| o != item)
        .filter_map(|&o| layers.items.get(o))
        .any(|o| o.groups.contains(&group) && (!o.stand_in || o.size.main > 0.0) && o.cross > it.cross);
    let frames = layers.groups.iter().enumerate().any(|(g, inner)| {
        let [m0, c0, m1, _] = inner.frame;
        inside(layers, g, group) && !it.groups.contains(&g) && m0 <= main && m1 >= main && c0 >= far
    });
    others || frames
}

/// Whether anything is beyond `item` across the flow in its rank: a node, a label, or the frame of a
/// group it isn't in.
fn walled(layers: &Layers, mains: &[f32], item: usize) -> bool {
    let Some(it) = layers.items.get(item) else { return false };
    let main = mains.get(it.rank).copied().unwrap_or(0.0);
    let far = it.cross + it.size.cross / 2.0;
    let rank = layers.ranks.get(it.rank).map(Vec::as_slice).unwrap_or_default();
    let others =
        rank.iter().filter(|&&o| o != item).filter_map(|&o| layers.items.get(o)).any(|o| (!o.stand_in || o.size.main > 0.0) && o.cross > it.cross);
    let frames = layers.groups.iter().enumerate().any(|(g, group)| {
        let [m0, c0, m1, _] = group.frame;
        !it.groups.contains(&g) && m0 <= main && m1 >= main && c0 >= far
    });
    others || frames
}

/// An arrow's points and its label's centre, in x and y.
type Placed = (Vec<(f32, f32)>, Option<(f32, f32)>);

/// The point in the drawing's own x and y, before it is moved into its margin.
fn to_xy(p: At, direction: Direction) -> (f32, f32) {
    match direction {
        Direction::LeftRight => (p.main, p.cross),
        Direction::RightLeft => (-p.main, p.cross),
        Direction::TopDown => (p.cross, p.main),
        Direction::BottomTop => (p.cross, -p.main),
    }
}

/// A frame (main and cross, low and high) as x, y low and high.
fn frame_xy(f: [f32; 4], direction: Direction) -> [f32; 4] {
    let (x0, y0) = to_xy(at(f[0], f[1]), direction);
    let (x1, y1) = to_xy(at(f[2], f[3]), direction);
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

/// Writes the positions into the renderer's layout, the drawing moved into its margin.
fn write(layout: &mut Layout, ids: &[String], layers: &Layers, mains: &[f32], routes: &[Route], direction: Direction) {
    let mut boxes: Vec<[f32; 4]> = Vec::new();
    let mut centres: Vec<(f32, f32)> = Vec::with_capacity(ids.len());
    for (id, item) in ids.iter().zip(&layers.items) {
        let (x, y) = to_xy(at(mains.get(item.rank).copied().unwrap_or(0.0), item.cross), direction);
        centres.push((x, y));
        if let Some(n) = layout.nodes.get(id) {
            boxes.push([x - n.width / 2.0, y - n.height / 2.0, x + n.width / 2.0, y + n.height / 2.0]);
        }
    }
    let frames: Vec<[f32; 4]> = layers.groups.iter().map(|g| frame_xy(g.frame, direction)).collect();
    boxes.extend(frames.iter().copied());
    let routes_xy: Vec<Placed> =
        routes.iter().map(|r| (r.points.iter().map(|&p| to_xy(p, direction)).collect(), r.label.map(|p| to_xy(p, direction)))).collect();
    for ((points, label), edge) in routes_xy.iter().zip(&layout.edges) {
        boxes.extend(points.iter().map(|&(x, y)| [x, y, x, y]));
        if let (Some((x, y)), Some(t)) = (label, &edge.label) {
            boxes.push([x - t.width / 2.0, y - t.height / 2.0, x + t.width / 2.0, y + t.height / 2.0]);
        }
    }
    let left = boxes.iter().map(|b| b[0]).fold(f32::MAX, f32::min);
    let top = boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min);
    let (dx, dy) = (MARGIN - left, MARGIN - top);
    for (id, &(x, y)) in ids.iter().zip(&centres) {
        if let Some(n) = layout.nodes.get_mut(id) {
            n.x = x + dx - n.width / 2.0;
            n.y = y + dy - n.height / 2.0;
        }
    }
    for ((points, label), edge) in routes_xy.into_iter().zip(layout.edges.iter_mut()) {
        edge.points = points.into_iter().map(|(x, y)| (x + dx, y + dy)).collect();
        edge.label_anchor = label.map(|(x, y)| (x + dx, y + dy)).or(edge.label_anchor);
    }
    // Each group's frame, matched to the renderer's by its nodes.
    for sub in &mut layout.subgraphs {
        let Some(g) = layers
            .groups
            .iter()
            .position(|g| g.members.len() == sub.nodes.len() && g.members.iter().all(|&m| ids.get(m).is_some_and(|id| sub.nodes.contains(id))))
        else {
            continue;
        };
        if let Some(f) = frames.get(g) {
            sub.x = f[0] + dx;
            sub.y = f[1] + dy;
            sub.width = f[2] - f[0];
            sub.height = f[3] - f[1];
        }
    }
    // A group's stand-in for arrows to it is its frame.
    let subs: Vec<[f32; 4]> = layout.subgraphs.iter().map(|s| [s.x, s.y, s.width, s.height]).collect();
    for n in layout.nodes.values_mut() {
        if let Some(&[x, y, w, h]) = n.anchor_subgraph.and_then(|s| subs.get(s)) {
            (n.x, n.y, n.width, n.height) = (x, y, w, h);
        }
    }
    // The far edges from the lowest up: the drawing can lie wholly below zero before it is moved.
    layout.width = boxes.iter().map(|b| b[2]).fold(f32::MIN, f32::max) + dx + MARGIN;
    layout.height = boxes.iter().map(|b| b[3]).fold(f32::MIN, f32::max) + dy + MARGIN;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The renderer's layout of `source`, then this module's.
    fn laid(source: &str) -> (Layout, bool) {
        let mut graph = mermaid_rs_renderer::parse_mermaid_strict(source).unwrap_or_else(|e| panic!("{source}: {e}")).graph;
        for edge in &mut graph.edges {
            if let Some(label) = edge.label.as_mut() {
                *label = super::super::unquote(label);
            }
        }
        let options = mermaid_rs_renderer::RenderOptions::default();
        let mut layout = mermaid_rs_renderer::compute_layout(&graph, &options.theme, &options.layout);
        let ours = relayout(&graph, &mut layout);
        (layout, ours)
    }

    const SAMPLES: [&str; 22] = [
        "flowchart LR\n    U[\"업로드<br>로컬 NAS /share/files\"] -->|\"sendFile 배치<br>ECM 등록 · 로컬 삭제\"| E[\"ECM 문서\"]\n    E -->|\"ECM 자동 변환\"| P[\"PDF 변환본\"]\n    E -->|\"OCR 마스킹 배치<br>editDocument 버전업\"| M[\"마스킹본<br>ECM 최신 버전\"]\n    P -->|\"뷰어 주석 저장<br>changePdf\"| P2[\"주석 PDF\"]\n    M --> D1[\"downloadFile<br>/api/cmmn/file/{fileId}\"]\n    P2 --> D2[\"downloadPdfFile<br>/api/cmmn/file/{fileId}/pdf\"]",
        "flowchart LR\n    A[\"운영 레거시 DB\"] -->|\"1 시험 이관<br>공고 1개 사람 + 첨부 메타\"| B[\"개발 DB\"]\n    N[\"운영 레거시 NAS\"] -->|\"2 그 파일만 임시 복사\"| L[\"로컬 폴더\"]\n    B --> APP[\"3 로컬 앱\"]\n    L --> APP\n    APP -->|\"4 해시 대조 · 이력 확인\"| X[\"5 같은 날 삭제\"]",
        "flowchart TD\n    A[시작] --> B{확인}\n    B -->|예| C[처리]\n    B -->|아니오| D[다시 보기]\n    D --> B",
        "flowchart TD\n    A((원)) --> B([둥근 모양])\n    A --> C{조건}\n    C -->|예| D[(DB)]\n    C -->|아니오| E>깃발]\n    D --> F[끝]\n    E --> F\n    B --> F",
        "flowchart RL\n    A[하나] -->|첫째| B[둘]\n    B --> C[셋]\n    A --> C",
        // An arrow to its own node, in a chain left to right.
        "flowchart LR\n    L[\"원본 전체\"] -->|\"준비 - 오래 걸려도 됨\"| T[\"임시 표<br>다섯 개 + 키\"]\n    T -->|\"검증 - 칸마다 비교\"| T\n    T -->|\"전환 - 짧게 한 번\"| S[\"운영 표<br>바꿀 것만\"]\n    S --> V[\"조회 뷰\"]\n    V --> P[\"화면 여럿\"]",
        // Groups, arrows between them both ways, and one group of a single node.
        "flowchart TB\n    subgraph day[\"매일\"]\n        A[(신청)] --> R1[(요청)]\n        R1 -->|API| S1[(결과)]\n    end\n    subgraph check[\"보강\"]\n        Q{{\"조회\"}} --> T[(확인)]\n    end\n    A -. \"후보\" .-> Q\n    T -. \"가드\" .-> R1\n    subgraph month[\"매월\"]\n        S1 --> R2[(월 요청)]\n        R2 --> C{\"한도\"}\n        C -.-> P[(이력)]\n        C -->|통과| G[(대상)]\n    end\n    subgraph stop[\"중단\"]\n        X[(중단 표)]\n    end\n    G -. \"등록\" .-> X\n    X -. \"막기\" .-> OK[승인]\n    G --> OK",
        // Groups inside groups.
        "flowchart LR\n    subgraph OUT[바깥]\n        A --> B\n        subgraph IN[안]\n            C --> D\n        end\n    end\n    B --> C\n    D --> E\n    Z --> A",
        // Arrows from and to groups, one going back.
        "flowchart TB\n    subgraph day[\"매일\"]\n        A[신청] --> B[요청]\n    end\n    subgraph month[\"매월\"]\n        C[후보] -->|6 미만| D[선정]\n        C -->|6 이상| E[제외]\n    end\n    day ==>|적재 후| month\n    month -. 보호 .-> P[삭제]\n    P -. 대상 .-> day\n    X[수동 구제] --> D",
        // A group of nodes without arrows and an arrow leaving the group, beside a request leading to
        // a decision with two outcomes.
        "flowchart LR\n    subgraph APPS[\"번호가 적힌 신청서\"]\n        E[\"교육<br>신청 · 수강 · 취소\"]\n        F[\"수당\"]\n        C[\"상담\"]\n        L[\"자문\"]\n        B[\"창업\"]\n        G[\"연계\"]\n    end\n    R[\"번호 없는 신청<br>확인값만\"]\n    Q{\"확인값이 회원과<br>같은가\"}\n    M[\"회원 · 키 = 번호\"]\n    N[\"비회원 · 키 = 같은 확인값의<br>최근 접수번호\"]\n    APPS -->|\"번호\"| M\n    R --> Q\n    Q -->|\"같다\"| M\n    Q -->|\"없다\"| N",
        // Two groups side by side, linked across.
        "flowchart LR\n    subgraph PLAN[\"화면 — 계획\"]\n        H31[\"가 화면 수강·수료 조회\"]\n        H21[\"나 화면 수당 조회 ✅\"]\n        H11[\"다 화면<br>정리 상담·철거 조회<br>✅\"]\n        H12[\"라 화면 자문 ✅\"]\n        H41[\"마 화면 창업\"]\n        H23[\"바 화면 장려금 신·구<br>✅\"]\n        H22[\"사 화면 연계 수당 ✅\"]\n    end\n    subgraph NOW[\"상세 창 — 개발\"]\n        S1[\"교육 ② ③ ④ ㉔ ⑤\"]\n        S2[\"수당 · 추천서<br>⑥ ⑦ ㉕ ㉖\"]\n        S3[\"상담 ⑧ ⑨ ⑩\"]\n        S4[\"자문 ⑪ ⑫ ⑬\"]\n        S5[\"창업 · 진단<br>⑭ ⑮ ⑯ ㉗\"]\n        S8[\"복합 연계 ㉘\"]\n        S6[\"장려금 ⑰ ⑱ ⑲\"]\n        S7[\"연계 수당 ⑳ ㉑ ㉒ ㉓\"]\n    end\n    H31 -.-> S1\n    H21 -.-> S2\n    H11 -.-> S3\n    H12 -.-> S4\n    H41 -.-> S5\n    H11 -.-> S8\n    H12 -.-> S8\n    H41 -.-> S8\n    H23 -.-> S6\n    H22 -.-> S7",
        // Left to right, everything placed above where it started.
        "flowchart LR\n    APP[\"앱\"]\n    APP -->|\"기본 연결 DB\"| S[(\"기본 DB<br>지급 이력 표\")]\n    APP -->|\"따로 연결<br>표 주인 계정으로\"| H[(\"옮겨 온 표<br>원래 이름 그대로\")]\n    H -.- DEV[\"개발 계정\"]\n    H -.- OPS[\"운영 계정<br>접속 계정 이름\"]",
        // A decision beside a group in its rank, an arrow from it to a node across from the group.
        "flowchart LR\n    subgraph APPS[\"번호가 적힌 신청서\"]\n        E[\"교육<br>신청 · 수강 · 취소\"]\n        F[\"수당\"]\n        C[\"상담\"]\n    end\n    R[요청] --> Q{판단}\n    Q -->|\"아니오\"| N[비회원]\n    Q -->|\"예\"| M[회원]\n    E --> M",
        // The same written the other way round: the decision first, the group after it.
        "flowchart LR\n    R[\"번호 없는 신청<br>확인값만\"] --> Q{\"확인값이 회원과<br>같은가\"}\n    Q -->|\"같다\"| M[\"회원 · 키 = 번호\"]\n    Q -->|\"없다\"| N[\"비회원 · 키 = 같은 확인값의<br>최근 접수번호\"]\n    subgraph APPS[\"번호가 적힌 신청서\"]\n        E[\"교육<br>신청 · 수강 · 취소\"]\n        F[\"수당\"]\n        C[\"상담\"]\n        L[\"자문\"]\n        B[\"창업\"]\n        G[\"연계\"]\n    end\n    APPS -->|\"번호\"| M",
        // A node with an arrow to itself that arrows also come back into, from below, by its side.
        "flowchart TD\n    C[\"전체 조회<br>저장 없음\"] --> E[\"검토 · 수정 화면<br>빈칸 · 다시 지정\"]\n    E -->|선택 삭제 · 행마다 수정| E\n    E -->|저장| F{\"검증<br>필수값 · 일자 · 겹침\"}\n    F -->|실패| G[\"사유 안내<br>화면 유지\"]\n    G --> E\n    F -->|통과| H[\"서버 저장\"]",
        // Two groups one above the other, each a request and its answer coming back.
        "flowchart LR\n    subgraph OUT[\"① 제공 (가 기관 → 나 기관) 이번 대상\"]\n      A1[\"나 기관 / 조회 시스템\"] -->|\"번호로 조회 요청\"| A2[\"가 기관<br/>ProvideController\"]\n      A2 -->|\"응답 (암호화)\"| A1\n    end\n    subgraph IN[\"② 조회 (가 기관 → 다 기관) 반대 방향 · 참고\"]\n      B1[\"가 기관<br/>requestBatch(배치/URL)\"] -->|\"번호 SOAP 요청\"| B2[\"다 기관<br/>HistoryService\"]\n      B2 -->|\"이력 응답\"| B1\n    end",
        // Two labelled arrows from one node into two side by side, wider than the nodes, and another
        // arrow into one of them from further back.
        "flowchart TD\n    S((시작)) --> A(대기)\n    A -->|승인함 + 본인확인| B(승인)\n    A -->|승인하지 않음| C(거절)\n    B -->|취소 - 기록 즉시 삭제| C\n    C -->|다시 승인 - 본인확인 다시| B\n    B -->|보관기간 경과 - 기록 삭제| D(만료)\n    C --> E((끝))\n    D --> E",
        // The same as a state diagram.
        "stateDiagram-v2\n    [*] --> 대기\n    대기 --> 승인 : 승인함 + 본인확인\n    대기 --> 거절 : 승인하지 않음\n    승인 --> 거절 : 취소 - 기록 즉시 삭제\n    거절 --> 승인 : 다시 승인 - 본인확인 다시\n    승인 --> 만료 : 보관기간 경과 - 기록 삭제\n    거절 --> [*]\n    만료 --> [*]",
        // Two arrows going down far, past a group, the nodes beside it and into another group.
        "flowchart TB\n    S[(\"판매 기록<br>예전 표\")]\n    L[(\"발급 대장<br>DOC_LEDGER<br>옮겨 온 표\")]\n    C[\"공통 모듈<br>대장 읽기(5년 안)<br>규칙 일곱 가지\"]\n    subgraph PT[\"고객 — 내 서류 신청(예전 화면)\"]\n        direction TB\n        PS[\"판매 행<br>목록 쿼리\"]\n        PL[\"예전 행 붙이기<br>appendRows\"]\n        PV[\"한 목록에 모두<br>골라서 신청\"]\n        PW[\"신청 저장 POST /api/docs<br>applyLedger — 대장 다시 읽기\"]\n        PS --> PV\n        PL --> PV\n        PV --> PW\n    end\n    subgraph AD[\"관리자 — 대장 발급 /docs/ledger\"]\n        direction TB\n        AN[\"발급 이력<br>GET history\"]\n        AF[\"발급 창 — 대장 찾기<br>GET list\"]\n        AI[\"발급 정보 창<br>POST issue\"]\n        AN -->|\"발급\"| AF\n        AF --> AI\n    end\n    S --> PS\n    L --> C\n    C --> PL\n    C --> AI\n    L --> AF\n    PW --> P[(\"발급본<br>DOC_ISSUED\")]\n    AI --> P\n    P -->|\"대장 행이 있으면 · 본인 N / 대리 Y\"| H[(\"연결 이력<br>DOC_LINK\")]\n    P -->|\"연결 행 없음\"| CI[\"예전 발급 관리<br>판매 발급만\"]\n    H -->|\"연결 행 있음\"| AN",
        // Five groups side by side, each reaching over many ranks, arrows between them all.
        "flowchart TB\n    subgraph HQ[\"본사 화면\"]\n        H1[\"1 메뉴 등록<br>빵 · 케이크 · 쿠키<br>음료 · 선물 세트\"]\n        H2[\"2 행사 · 추첨\"]\n        H6[\"6 재고 확인<br>수량 입력 · 마감 버튼\"]\n        HB[\"6 자동 마감 작업<br>영업 끝난 다음 날\"]\n    end\n    subgraph APP[\"주문 앱\"]\n        O1[\"2 주문\"]\n        O7[\"7 내 주문 · 영수증\"]\n    end\n    subgraph SHOP[\"매장 DB\"]\n        TP[(\"TEMPLATE<br>화면 모양 옛 · 새\")]\n        MN[(\"MENU<br>메뉴 · 분류\")]\n        BK[(\"BAKE_DAY<br>굽는 날\")]\n        FM[(\"FARM_ITEM<br>농장 재료 지정<br>옛 메뉴만\")]\n        EV[(\"EVENT<br>행사 · 기간\")]\n        OR[(\"ORDER<br>주문서 · 주문자 아이디\")]\n        WN[(\"WINNER<br>추첨 결과\")]\n        MB[(\"MEMBER<br>손님 아이디 · 카드 번호\")]\n        IN[(\"IN_HARVEST<br>들어온 수확 · 품목별\")]\n        IG[(\"IN_GRADE<br>등급별 수확\")]\n        SD[(\"STOCK_DAY<br>날짜별 남은 수량\")]\n        ST[(\"STOCK<br>판매율 · 마감 · 영수증 번호\")]\n    end\n    subgraph SHIP[\"배송 서버\"]\n        S3[\"3 보내기 /order<br>메뉴 · 주문자\"]\n        S5[\"5 받기 작업 매일<br>새벽 수확량<br>아침 등급표\"]\n        S7[\"7 다른 매장<br>재고 정보 제공\"]\n    end\n    subgraph FARM[\"협력 농장 farm.example — 밭\"]\n        F3[(\"FARM_ORDER<br>FARM_ORDER_ITEM<br>받은 메뉴 · 주문자\")]\n        F4[\"4 농부가 밭에서 수확<br>같은 아이디로 기록\"]\n        FH[(\"V_HARVEST<br>품목별 수확 기록\")]\n        FG[(\"V_GRADE<br>등급 분류<br>상품 · 보통 · 가공용\")]\n    end\n\n    TP -.->|\"어느 화면을 쓰나\"| H1\n    H1 --> MN\n    H1 --> BK\n    H1 -->|\"옛 메뉴만\"| FM\n    H2 --> EV\n    O1 --> OR\n    H2 --> WN\n    MN -->|\"3\"| S3\n    OR -->|\"3\"| S3\n    S3 --> F3\n    F4 --> FH\n    FH -->|\"등급으로 나눔\"| FG\n    FH --> S5\n    FG --> S5\n    S5 -->|\"5\"| IN\n    S5 -->|\"5\"| IG\n    FM -->|\"지정 재료\"| H6\n    IN -->|\"농부 = 주문자 아이디<br>옛 방식 확인\"| H6\n    IG -->|\"카드 = 손님 번호\"| MB\n    MB -->|\"새 수량 표시<br>선물 → 상품 · 그 밖 → 보통\"| H6\n    MB -->|\"보통 등급 열 개\"| HB\n    H6 --> SD\n    HB --> SD\n    SD --> ST\n    ST --> O7\n    ST --> S7\n    ST -.->|\"옛 메뉴만<br>마감 뒤 주문자 다시 보냄\"| S3",
        // Two arrows into a group's first node from either side, under its two-line title.
        "flowchart TB\n    A[\"손님 주문서 작성<br>포장 여부 — 미선택으로 제출\"] --> R[(\"주문 접수<br>BAKERY_ORDER<br>PACK_YN = N\")]\n    subgraph M[\"가게 주문 상세 — 포장 탭(packTab)\"]\n        direction TB\n        T[\"탭 열기<br>주문 접수가 끝난 건이면 늘 열림<br>OrderDetail checkTab\"]\n        F[\"조회 GET find<br>포장 문구 · 포장 여부 · 고를 수 있는지\"]\n        S[\"«포장합니다.» 선택 → [포장 저장]<br>확인 창 → POST pack\"]\n        T --> F --> S\n    end\n    R --> T\n    S -->|\"가게가 다시 확인<br>본인 · 주문 완료 · 지금 N\"| Y[(\"주문 접수<br>PACK_YN = Y<br>수정자 · 수정일시\")]\n    Y --> F2[\"화면 다시 조회 → 보기만\"]\n    G[\"점원 — 주문 관리 › 오늘<br>주문 목록 GET order\"] -->|\"행 누름\"| T",
        // Arrows out of one group fanning into another, and from that group's nodes into two ledgers
        // beside it, each ledger taking its arrows at one point.
        "flowchart LR\n    subgraph ASK[\"묻는 곳\"]\n        K[\"매장 계산대<br>회원번호로 묻는다\"]\n        W[\"배달 앱<br>주문번호로 묻는다\"]\n    end\n    subgraph API[\"빵집 API 4종\"]\n        B[\"식빵<br>breadLoafData\"]\n        R[\"케이크<br>cakeOrderData\"]\n        C[\"쿠키<br>cookieBoxData\"]\n        S[\"포장 취소<br>packCancelData\"]\n    end\n    N[(\"본점 장부<br>MAIN_BOOK\")]\n    L[(\"옛 장부<br>옮긴 계정 OLD_LEDGER\")]\n    K --> B\n    K --> R\n    K --> C\n    W --> S\n    B --> N\n    B --> L\n    R --> N\n    R --> L\n    C --> N\n    C --> L\n    S --> N",
    ];

    const GROUP_AND_DECISION: usize = 9;
    const TWO_COLUMNS: usize = 10;
    const DECISION_FIRST: usize = 13;
    const ANSWERS_IN_GROUPS: usize = 15;
    const LONG_ARROWS: usize = 18;
    const FIVE_GROUPS: usize = 19;
    const TITLE_CROSSED: usize = 20;
    const LEDGERS: usize = 21;

    fn meet(a: [f32; 4], b: [f32; 4]) -> bool {
        a[0] < b[2] - 0.5 && b[0] < a[2] - 0.5 && a[1] < b[3] - 0.5 && b[1] < a[3] - 0.5
    }

    fn node_boxes(layout: &Layout) -> Vec<[f32; 4]> {
        layout.nodes.values().filter(|n| n.anchor_subgraph.is_none()).map(|n| [n.x, n.y, n.x + n.width, n.y + n.height]).collect()
    }

    #[test]
    fn nodes_and_labels_never_overlap_and_stay_in_the_drawing() {
        for source in SAMPLES {
            let (layout, ours) = laid(source);
            assert!(ours, "{source}: laid out in layers");
            let nodes = node_boxes(&layout);
            for (i, a) in nodes.iter().enumerate() {
                assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[2] <= layout.width && a[3] <= layout.height, "{source}: node inside");
                for b in nodes.iter().skip(i + 1) {
                    assert!(!meet(*a, *b), "{source}: nodes {a:?} and {b:?} overlap");
                }
            }
            let labels: Vec<[f32; 4]> = layout
                .edges
                .iter()
                .filter_map(|e| Some((e.label.as_ref()?, e.label_anchor?)))
                .map(|(t, (x, y))| [x - t.width / 2.0, y - t.height / 2.0, x + t.width / 2.0, y + t.height / 2.0])
                .collect();
            for (i, l) in labels.iter().enumerate() {
                assert!(!nodes.iter().any(|n| meet(*l, *n)), "{source}: label {l:?} over a node");
                assert!(!labels.iter().skip(i + 1).any(|o| meet(*l, *o)), "{source}: labels overlap");
                assert!(l[0] >= 0.0 && l[1] >= 0.0 && l[2] <= layout.width && l[3] <= layout.height, "{source}: label inside");
            }
        }
    }

    #[test]
    fn a_group_frames_its_nodes_and_nothing_else() {
        for source in SAMPLES {
            let (layout, _) = laid(source);
            for sub in &layout.subgraphs {
                let frame = [sub.x, sub.y, sub.x + sub.width, sub.y + sub.height];
                assert!(
                    frame[0] >= 0.0 && frame[1] >= 0.0 && frame[2] <= layout.width + 0.5 && frame[3] <= layout.height + 0.5,
                    "{source}: frame inside"
                );
                for n in layout.nodes.values().filter(|n| n.anchor_subgraph.is_none()) {
                    let b = [n.x, n.y, n.x + n.width, n.y + n.height];
                    if sub.nodes.contains(&n.id) {
                        assert!(b[0] >= frame[0] && b[1] >= frame[1] && b[2] <= frame[2] && b[3] <= frame[3], "{source}: {} in {}", n.id, sub.label);
                    } else {
                        assert!(!meet(b, frame), "{source}: {} is out of {}", n.id, sub.label);
                    }
                }
                // Its title is above its nodes.
                let title_bottom = sub.y + 12.0 + sub.label_block.height;
                for n in layout.nodes.values().filter(|n| sub.nodes.contains(&n.id)) {
                    assert!(n.y >= title_bottom - 0.5, "{source}: {} below the title of {}", n.id, sub.label);
                }
            }
        }
    }

    #[test]
    fn an_arrow_into_a_group_bends_before_its_frame_not_across_its_title() {
        let mut checked = 0;
        for source in SAMPLES.iter().filter(|s| s.starts_with("flowchart TB") || s.starts_with("flowchart TD")) {
            let (layout, _) = laid(source);
            for sub in layout.subgraphs.iter().filter(|s| !s.label.trim().is_empty()) {
                // From the frame's top to below the title, across the frame.
                let band = [sub.x, sub.y + 0.5, sub.x + sub.width, sub.y + 12.0 + sub.label_block.height];
                for e in &layout.edges {
                    for w in e.points.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        if (a.1 - b.1).abs() < 0.01 && (a.0 - b.0).abs() > 0.5 {
                            let across = [a.0.min(b.0), a.1, a.0.max(b.0), a.1];
                            let inside = across[0] < band[2] && across[2] > band[0] && across[1] > band[1] && across[1] < band[3];
                            assert!(!inside, "{source}: {} -> {} turns across the title of {}", e.from, e.to, sub.label);
                        }
                    }
                }
                checked += 1;
            }
        }
        assert!(checked >= 3, "the samples' titled groups");
        // Both arrows into the first node turn above the frame, apart, and come in straight.
        let (layout, _) = laid(SAMPLES[TITLE_CROSSED]);
        let (Some(frame), Some(t)) = (layout.subgraphs.first(), layout.nodes.get("T")) else { panic!("the group and its first node") };
        let turns: Vec<f32> = layout
            .edges
            .iter()
            .filter(|e| e.to == "T")
            .map(|e| {
                assert!(e.points.len() >= 3, "{} -> T bends", e.from);
                let [.., p, q] = e.points[..] else { panic!("{} -> T", e.from) };
                assert!((p.0 - q.0).abs() < 0.01 && q.1 <= t.y + 0.5, "{} -> T comes in straight", e.from);
                p.1
            })
            .collect();
        assert_eq!(turns.len(), 2);
        assert!(turns.iter().all(|&y| y < frame.y - 4.0), "turns {turns:?} above the frame at {}", frame.y);
    }

    /// The distance from a point to a polyline.
    fn off_line(p: (f32, f32), points: &[(f32, f32)]) -> f32 {
        points
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = dx * dx + dy * dy;
                let t = if len > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
                ((a.0 + t * dx - p.0).powi(2) + (a.1 + t * dy - p.1).powi(2)).sqrt()
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn arrows_between_two_ranks_turn_apart_clear_of_nodes_and_frames() {
        let (layout, ours) = laid(SAMPLES[LEDGERS]);
        assert!(ours);
        // Each stretch across the flow (up or down here): its arrow, its x and its two ends.
        let mut across: Vec<(usize, f32, f32, f32)> = Vec::new();
        for (k, e) in layout.edges.iter().enumerate() {
            for w in e.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                if (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() > 0.5 {
                    across.push((k, a.0, a.1.min(b.1), a.1.max(b.1)));
                }
            }
        }
        assert!(across.len() >= 6, "{across:?}");
        for &(k, x, y0, y1) in &across {
            let e = &layout.edges[k];
            for n in layout.nodes.values().filter(|n| n.anchor_subgraph.is_none() && n.y < y1 && n.y + n.height > y0) {
                let off = if x < n.x { n.x - x } else { x - (n.x + n.width) };
                assert!(off >= TRACK_CLEAR - 0.5, "{} -> {} turns {off} from {}", e.from, e.to, n.id);
            }
            for sub in layout.subgraphs.iter().filter(|s| s.y < y1 && s.y + s.height > y0) {
                for side in [sub.x, sub.x + sub.width] {
                    assert!(
                        (x - side).abs() >= TRACK_CLEAR - 0.5,
                        "{} -> {} turns {} from the frame of {}",
                        e.from,
                        e.to,
                        (x - side).abs(),
                        sub.label
                    );
                }
            }
            // Apart from the others beside it, but those coming into the same point: they join.
            for &(j, other_x, o0, o1) in across.iter().filter(|o| o.0 != k) {
                let o = &layout.edges[j];
                let joined = o.to == e.to && o.points.last() == e.points.last();
                if !joined && o0 < y1 && o1 > y0 {
                    assert!(
                        (x - other_x).abs() >= TRACK_GAP - 0.5,
                        "{} -> {} and {} -> {} turn {} apart",
                        e.from,
                        e.to,
                        o.from,
                        o.to,
                        (x - other_x).abs()
                    );
                }
            }
        }
        // A ledger takes its arrows at one point, the one coming straight across too.
        for id in ["N", "L"] {
            let ends: Vec<(f32, f32)> = layout.edges.iter().filter(|e| e.to == id).filter_map(|e| e.points.last().copied()).collect();
            assert!(ends.len() >= 3 && ends.windows(2).all(|w| (w[0].1 - w[1].1).abs() < 0.5), "{id}: {ends:?}");
        }
    }

    #[test]
    fn a_label_sits_on_its_arrow_and_an_arrow_joins_its_nodes() {
        for source in SAMPLES {
            let (layout, _) = laid(source);
            for e in &layout.edges {
                assert!(e.points.len() >= 2, "{source}: {} -> {} has a route", e.from, e.to);
                // An arrow to its own node too, on its far stretch.
                if let (Some(anchor), Some(_)) = (e.label_anchor, e.label.as_ref()) {
                    assert!(off_line(anchor, &e.points) < 0.5, "{source}: the label of {} -> {} is on it", e.from, e.to);
                }
                for (end, id) in [(e.points.first(), &e.from), (e.points.last(), &e.to)] {
                    let (Some(&(x, y)), Some(n)) = (end, layout.nodes.get(id)) else { continue };
                    let near = x >= n.x - 0.5 && x <= n.x + n.width + 0.5 && y >= n.y - 0.5 && y <= n.y + n.height + 0.5;
                    assert!(near, "{source}: {} -> {} ends on {id}", e.from, e.to);
                }
            }
        }
    }

    /// How many times `points` turn.
    fn bends(points: &[(f32, f32)]) -> usize {
        points
            .windows(3)
            .filter(|w| {
                let [a, b, c] = w else { return false };
                ((b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)).abs() > 0.5
            })
            .count()
    }

    #[test]
    fn an_arrow_crossing_ranks_bends_only_where_something_is_in_the_way() {
        // Beside the node of the rank it passes, it runs on straight.
        let (layout, ours) = laid(SAMPLES[4]);
        assert!(ours);
        let e = layout.edges.iter().find(|e| e.from == "A" && e.to == "C").unwrap();
        assert_eq!(bends(&e.points), 0, "{:?}", e.points);
        // Past a group and the nodes beside it into another group: once round a node or a frame in
        // its way, and into its node (two turns each).
        let (layout, ours) = laid(SAMPLES[LONG_ARROWS]);
        assert!(ours);
        for (from, to) in [("L", "AF"), ("C", "AI")] {
            let e = layout.edges.iter().find(|e| e.from == from && e.to == to).unwrap();
            assert!(bends(&e.points) <= 4, "{from} -> {to} bends {} times: {:?}", bends(&e.points), e.points);
        }
    }

    #[test]
    fn ranks_follow_the_arrows() {
        let (layout, _) = laid(SAMPLES[0]);
        let x = |id: &str| layout.nodes.get(id).map(|n| n.x).unwrap_or_default();
        assert!(x("U") < x("E") && x("E") < x("P") && x("P") < x("P2") && x("P2") < x("D2"), "left to right along the flow");
        let mid = |id: &str| layout.nodes.get(id).map(|n| n.x + n.width / 2.0).unwrap_or_default();
        assert!((mid("P") - mid("M")).abs() < 1.0, "the two ECM outcomes share a rank");
        let y = |id: &str| layout.nodes.get(id).map(|n| n.y + n.height / 2.0).unwrap_or_default();
        assert!(y("P") < y("E") && y("E") < y("M"), "the document sits between the two it leads to");
        assert!((y("U") - y("E")).abs() < 1.0, "a chain runs straight");
        let (td, _) = laid(SAMPLES[2]);
        let top = |id: &str| td.nodes.get(id).map(|n| n.y).unwrap_or_default();
        assert!(top("A") < top("B") && top("B") < top("C"), "top down");
        // An arrow to its own node doesn't break the chain: it runs on, left to right, in a line.
        let (lr, _) = laid(SAMPLES[5]);
        let x = |id: &str| lr.nodes.get(id).map(|n| n.x).unwrap_or_default();
        assert!(x("L") < x("T") && x("T") < x("S") && x("S") < x("V") && x("V") < x("P"), "the chain goes on");
        let y = |id: &str| lr.nodes.get(id).map(|n| n.y + n.height / 2.0).unwrap_or_default();
        assert!(["T", "S", "V", "P"].iter().all(|id| (y(id) - y("L")).abs() < 1.0), "in a line");
        // Groups follow the arrows too: a group led to sits after the one leading to it.
        let (g, _) = laid(SAMPLES[6]);
        let top = |id: &str| g.nodes.get(id).map(|n| n.y).unwrap_or_default();
        assert!(top("A") < top("R2") && top("R2") < top("G") && top("G") < top("X") && top("X") < top("OK"));
        // An arrow from a group to a group puts the one after the other.
        let (g, _) = laid(SAMPLES[8]);
        let top = |id: &str| g.nodes.get(id).map(|n| n.y).unwrap_or_default();
        assert!(top("B") < top("C") && top("E") < top("P"), "after the group led from");
        let frame = |label: &str| g.subgraphs.iter().find(|s| s.label == label).map(|s| (s.y, s.y + s.height)).unwrap_or_default();
        assert!(frame("매일").1 < frame("매월").0, "the frames one after the other");
    }

    #[test]
    fn a_group_of_nodes_without_arrows_keeps_one_rank_in_the_order_written() {
        for source in [SAMPLES[GROUP_AND_DECISION], SAMPLES[DECISION_FIRST]] {
            group_in_one_rank(source);
        }
    }

    fn group_in_one_rank(source: &str) {
        let (layout, ours) = laid(source);
        assert!(ours);
        // Middle across, middle down, top and bottom.
        let node = |id: &str| layout.nodes.get(id).map(|n| (n.x + n.width / 2.0, n.y + n.height / 2.0, n.y, n.y + n.height)).unwrap_or_default();
        let members = ["E", "F", "C", "L", "B", "G"];
        // One rank: the node standing for the group's arrow no longer moves on to the next, taking
        // the group over two ranks and the decision sharing that rank below the group's frame.
        for id in members {
            assert!((node(id).0 - node("E").0).abs() < 1.0, "{id} in the group's rank");
        }
        for pair in members.windows(2) {
            assert!(node(pair[0]).3 < node(pair[1]).2, "{pair:?} in the order written");
        }
        // The frame as tall as its nodes need: no room left over.
        let Some(frame) = layout.subgraphs.first() else { panic!("a frame") };
        let nodes: f32 = members.iter().map(|id| node(id).3 - node(id).2).sum();
        let need = nodes + 5.0 * NODE_GAP + GROUP_PAD + 12.0 + frame.label_block.height + TITLE_BELOW;
        assert!(frame.height <= need + 1.0, "{} for {need}", frame.height);
        // The request leads straight on to the decision, in the group's rank, and on to its outcomes.
        assert!((node("R").1 - node("Q").1).abs() < 1.0, "a chain runs straight");
        assert!((node("Q").0 - node("E").0).abs() < 1.0, "the decision beside the group");
        assert!(node("R").0 < node("Q").0 && node("Q").0 < node("M").0 && node("Q").0 < node("N").0);
    }

    #[test]
    fn no_empty_band_runs_across_the_drawing() {
        // Left to right: no stretch top to bottom with nothing in it wider than nodes' room.
        let (layout, _) = laid(SAMPLES[TWO_COLUMNS]);
        let mut spans: Vec<(f32, f32)> = node_boxes(&layout).iter().map(|b| (b[1], b[3])).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut reach = spans.first().map_or(0.0, |s| s.1);
        for (lo, hi) in spans {
            assert!(lo - reach <= NODE_GAP + 1.0, "nothing from {reach} to {lo}");
            reach = reach.max(hi);
        }
    }

    #[test]
    fn the_drawing_is_as_large_as_what_is_drawn() {
        for source in SAMPLES {
            let (layout, _) = laid(source);
            let mut far = (f32::MIN, f32::MIN);
            let mut reach = |x: f32, y: f32| far = (far.0.max(x), far.1.max(y));
            for n in layout.nodes.values() {
                reach(n.x + n.width, n.y + n.height);
            }
            for s in &layout.subgraphs {
                reach(s.x + s.width, s.y + s.height);
            }
            for e in &layout.edges {
                for &(x, y) in &e.points {
                    reach(x, y);
                }
                if let (Some((x, y)), Some(t)) = (e.label_anchor, e.label.as_ref()) {
                    reach(x + t.width / 2.0, y + t.height / 2.0);
                }
            }
            assert!(
                (layout.width - far.0 - MARGIN).abs() < 1.0 && (layout.height - far.1 - MARGIN).abs() < 1.0,
                "{source}: {} × {} for {far:?}",
                layout.width,
                layout.height
            );
        }
    }

    #[test]
    fn an_arrow_keeps_out_of_the_frames_of_groups_it_does_not_join() {
        for (k, source) in SAMPLES.iter().enumerate() {
            let (layout, _) = laid(source);
            // An end's nodes: a group's for an arrow from or to the group.
            let nodes_of = |id: &String| match layout.nodes.get(id).and_then(|n| n.anchor_subgraph).and_then(|s| layout.subgraphs.get(s)) {
                Some(sub) => sub.nodes.clone(),
                None => vec![id.clone()],
            };
            // But the order app's arrow to the shop's tables, the office group between them and as
            // tall as the drawing: it crosses it ([`groups_side_by_side_keep_to_what_they_hold`]).
            for e in layout.edges.iter().filter(|e| !(k == FIVE_GROUPS && e.from == "O1")) {
                let ends: Vec<String> = nodes_of(&e.from).into_iter().chain(nodes_of(&e.to)).collect();
                for sub in layout.subgraphs.iter().filter(|s| !s.nodes.iter().any(|n| ends.contains(n))) {
                    let frame = [sub.x + 1.0, sub.y + 1.0, sub.x + sub.width - 1.0, sub.y + sub.height - 1.0];
                    for pair in e.points.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        let stretch = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
                        let cuts = stretch[0] < frame[2] && stretch[2] > frame[0] && stretch[1] < frame[3] && stretch[3] > frame[1];
                        assert!(!cuts, "{source}: {} -> {} through {}", e.from, e.to, sub.label);
                    }
                }
            }
        }
    }

    #[test]
    fn no_other_arrow_runs_through_a_label() {
        for source in SAMPLES {
            let (layout, _) = laid(source);
            for (i, e) in layout.edges.iter().enumerate() {
                let (Some((x, y)), Some(t)) = (e.label_anchor, e.label.as_ref()) else { continue };
                let b = [x - t.width / 2.0 + 1.0, y - t.height / 2.0 + 1.0, x + t.width / 2.0 - 1.0, y + t.height / 2.0 - 1.0];
                for other in layout.edges.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| o) {
                    for pair in other.points.windows(2) {
                        let (p, q) = (pair[0], pair[1]);
                        let through = p.0.min(q.0) < b[2] && p.0.max(q.0) > b[0] && p.1.min(q.1) < b[3] && p.1.max(q.1) > b[1];
                        assert!(!through, "{source}: {} -> {} through the label of {} -> {}", other.from, other.to, e.from, e.to);
                    }
                }
            }
        }
    }

    #[test]
    fn an_arrow_going_back_inside_a_group_goes_round_inside_its_frame() {
        let (layout, ours) = laid(SAMPLES[ANSWERS_IN_GROUPS]);
        assert!(ours);
        let frame = |id: &str| {
            let Some(s) = layout.subgraphs.iter().find(|s| s.nodes.iter().any(|n| n == id)) else { panic!("a frame round {id}") };
            [s.x, s.y, s.x + s.width, s.y + s.height]
        };
        let (out, inner) = (frame("A1"), frame("B1"));
        assert!(out[3] < inner[1], "the frames one above the other: {out:?} {inner:?}");
        let bottom = |id: &str| layout.nodes.get(id).map_or(0.0, |n| n.y + n.height);
        for (from, to, f) in [("A2", "A1", out), ("B2", "B1", inner)] {
            let Some(e) = layout.edges.iter().find(|e| e.from == from && e.to == to) else { panic!("{from} -> {to}") };
            // Round below its two nodes, and no further than its own frame.
            let low = e.points.iter().map(|p| p.1).fold(f32::MIN, f32::max);
            assert!(low > bottom(from).max(bottom(to)), "{from} -> {to} goes round below them");
            for &(x, y) in &e.points {
                assert!(x >= f[0] && x <= f[2] && y >= f[1] && y <= f[3], "{from} -> {to} at ({x}, {y}) inside {f:?}");
            }
            let (Some((x, y)), Some(t)) = (e.label_anchor, e.label.as_ref()) else { panic!("its label") };
            assert!(
                y - t.height / 2.0 >= f[1] && y + t.height / 2.0 <= f[3] && x - t.width / 2.0 >= f[0] && x + t.width / 2.0 <= f[2],
                "its label inside"
            );
        }
    }

    /// Where across an arrow runs furthest down (or along a horizontal flow's x, its y), and how far.
    fn longest_down(points: &[(f32, f32)]) -> (f32, f32) {
        let mut runs: Vec<(f32, f32)> = Vec::new();
        for w in points.windows(2) {
            let (p, q) = (w[0], w[1]);
            if (p.0 - q.0).abs() < 0.5 {
                match runs.iter_mut().find(|r| (r.0 - p.0).abs() < 0.5) {
                    Some(r) => r.1 += (q.1 - p.1).abs(),
                    None => runs.push((p.0, (q.1 - p.1).abs())),
                }
            }
        }
        runs.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0.0, 0.0))
    }

    #[test]
    fn groups_side_by_side_keep_to_what_they_hold() {
        let (layout, ours) = laid(SAMPLES[FIVE_GROUPS]);
        assert!(ours);
        // Each group's nodes spread across the drawing made it wider than all of them in one row.
        let row: f32 = layout.nodes.values().filter(|n| n.anchor_subgraph.is_none()).map(|n| n.width).sum();
        assert!(layout.width < row * 0.75, "{} wide, the nodes in a row {row}", layout.width);
        // A chain inside a group runs straight, the arrows leaving it bending in the gaps instead.
        for (from, to) in [("SD", "ST"), ("IG", "MB"), ("F4", "FH"), ("FH", "FG")] {
            let e = layout.edges.iter().find(|e| e.from == from && e.to == to).unwrap();
            assert_eq!(bends(&e.points), 0, "{from} -> {to}: {:?}", e.points);
        }
        // No arrow runs round the outside of the frames.
        let frames = &layout.subgraphs;
        let left = frames.iter().map(|f| f.x).fold(f32::MAX, f32::min);
        let right = frames.iter().map(|f| f.x + f.width).fold(f32::MIN, f32::max);
        for e in &layout.edges {
            assert!(e.points.iter().all(|p| p.0 > left && p.0 < right), "{} -> {} goes round: {:?}", e.from, e.to, e.points);
        }
        // An arrow to a group past another as tall as the drawing crosses it straight across.
        let office = frames.iter().find(|f| f.label == "본사 화면").unwrap();
        let e = layout.edges.iter().find(|e| e.from == "O1" && e.to == "OR").unwrap();
        for w in e.points.windows(2) {
            let (p, q) = (w[0], w[1]);
            let inside = p.0.max(q.0) > office.x
                && p.0.min(q.0) < office.x + office.width
                && p.1.max(q.1) > office.y
                && p.1.min(q.1) < office.y + office.height;
            assert!(!inside || (p.1 - q.1).abs() < 0.5, "O1 -> OR runs along inside 본사 화면: {:?}", e.points);
        }
        // A long arrow from one group to the next runs down the gap between them.
        let frame = |label: &str| frames.iter().find(|f| f.label == label).map(|f| (f.x, f.x + f.width)).unwrap();
        let (main, server) = (frame("매장 DB"), frame("배송 서버"));
        let (from_left, to_right) = if main.0 < server.0 { (main.1, server.0) } else { (server.1, main.0) };
        for from in ["MN", "OR"] {
            let e = layout.edges.iter().find(|e| e.from == from && e.to == "S3").unwrap();
            let (x, _) = longest_down(&e.points);
            assert!(x > from_left && x < to_right, "{from} -> S3 down at {x} outside the gap {from_left}..{to_right}: {:?}", e.points);
        }
    }

    #[test]
    fn what_it_cant_lay_out_keeps_the_renderers_layout() {
        // More nodes than it lays out.
        let mut long = String::from("flowchart LR\n");
        for i in 0..MAX_NODES {
            long.push_str(&format!("    N{i} --> N{}\n", i + 1));
        }
        // An arrow from a group to a node in it.
        let to_group = "flowchart LR\n    subgraph G[묶음]\n        A --> B\n    end\n    G --> A";
        for source in [long.as_str(), to_group] {
            let (_, ours) = laid(source);
            assert!(!ours, "{source}");
        }
    }
}
