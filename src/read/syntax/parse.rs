use syn::parse::{Parse, ParseStream};
use syn::{Attribute, ImplItem, Item, MacroDelimiter, TraitItem};

// one text of Rust, the way everything in here gets it
pub fn parse(text: &str) -> syn::Result<syn::File> {
    let mut code = syn::parse_file(text)?;
    code.items = unwrapped(code.items);
    Ok(code)
}

// cfg_net! { pub mod tcp; fn a() {} } only says when the code counts. What's in it is code like any other
fn unwrapped(items: Vec<Item>) -> Vec<Item> {
    let mut out = Vec::new();
    for mut item in items {
        if let Item::Macro(one) = &item && one.ident.is_none() && matches!(one.mac.delimiter, MacroDelimiter::Brace(_)) {
            let inner = syn::parse2::<syn::File>(one.mac.tokens.clone()).map(|f| f.items).unwrap_or_default();
            if !inner.is_empty() && !inner.iter().any(|i| matches!(i, Item::Verbatim(_))) { out.extend(unwrapped(inner)); continue }
        }
        match &mut item {
            Item::Mod(module) => if let Some((_, inner)) = &mut module.content { *inner = unwrapped(std::mem::take(inner)); },
            Item::Impl(one) => one.items = inside(std::mem::take(&mut one.items), &|i| if let ImplItem::Macro(m) = i { Some(&m.mac) } else { None }, &|i| matches!(i, ImplItem::Verbatim(_))),
            Item::Trait(one) => one.items = inside(std::mem::take(&mut one.items), &|i| if let TraitItem::Macro(m) = i { Some(&m.mac) } else { None }, &|i| matches!(i, TraitItem::Verbatim(_))),
            _ => {}
        }
        out.push(item);
    }
    out
}

// the same in an `impl` or a trait: impl Shop { cfg_net! { pub fn order() {} } }
fn inside<T: Parse>(items: Vec<T>, called: &dyn Fn(&T) -> Option<&syn::Macro>, strange: &dyn Fn(&T) -> bool) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        let inner = called(&item).filter(|m| matches!(m.delimiter, MacroDelimiter::Brace(_))).and_then(|m| m.parse_body::<All<T>>().ok()).map_or(Vec::new(), |all| all.0);
        if inner.is_empty() || inner.iter().any(strange) { out.push(item); } else { out.extend(inside(inner, called, strange)); }
    }
    out
}

struct All<T>(Vec<T>);
impl<T: Parse> Parse for All<T> {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Attribute::parse_inner(input)?; // #![cfg(unix)]
        let mut all = Vec::new();
        while !input.is_empty() { all.push(input.parse()?); }
        Ok(Self(all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_inside_macros_that_wrap_code() {
        let names = |text: &str| -> Vec<bool> { unwrapped(syn::parse_file(text).unwrap().items).iter().map(|i| matches!(i, Item::Macro(_))).collect() };
        assert_eq!(names("cfg_net! { mod a; cfg_io! { fn b() {} } }"), [false, false]);
        assert_eq!(names("bitflags! { struct A: u32 { const B = 1; } }"), [true]);
        assert_eq!(names("macro_rules! m { () => { fn a() {} } }"), [true]);
        let inner = |text: &str| -> String {
            unwrapped(syn::parse_file(text).unwrap().items).iter().flat_map(|i| match i {
                Item::Impl(i) => i.items.iter().map(|i| match i { ImplItem::Fn(f) => f.sig.ident.to_string(), ImplItem::Macro(_) => "macro".into(), _ => "?".into() }).collect::<Vec<_>>(),
                Item::Trait(i) => i.items.iter().map(|i| match i { TraitItem::Fn(f) => f.sig.ident.to_string(), TraitItem::Macro(_) => "macro".into(), _ => "?".into() }).collect(),
                _ => Vec::new(),
            }).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(inner("impl A { cfg_net! { #![x] pub fn a() {} cfg_io! { fn b(&self) {} } } fn c() {} }"), "a b c");
        assert_eq!(inner("trait A { cfg_net! { fn a(); } }"), "a");
        assert_eq!(inner("impl A { getters! { size: u32 } make!(a, b); }"), "macro macro"); // only the macro knows
    }
}
