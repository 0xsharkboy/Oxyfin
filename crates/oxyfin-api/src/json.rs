//! JSON key normalization and decoding.
//!
//! Jellyfin 10.x answers in PascalCase while 12.x answers in camelCase. The
//! models expect PascalCase, so the first letter of every object key is
//! uppercased while the document is read, without building an intermediate tree.

use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};

use crate::{Error, Result};

/// Parses `bytes` as JSON, uppercasing the first letter of every object key,
/// and deserializes it into `T`.
pub(crate) fn decode<T: DeserializeOwned>(route: &str, bytes: &[u8]) -> Result<T> {
    let decode_error = |source| Error::Decode {
        route: route.to_owned(),
        source,
    };
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = T::deserialize(Capitalized(&mut deserializer)).map_err(decode_error)?;
    deserializer.end().map_err(decode_error)?;
    Ok(value)
}

/// `key` with its first letter uppercased, borrowed when it already is.
fn capitalize(key: Cow<'_, str>) -> Cow<'_, str> {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return key;
    };
    let mut upper = first.to_uppercase();
    if upper.len() == 1 && upper.clone().next() == Some(first) {
        return key;
    }
    let mut owned = String::with_capacity(key.len() + upper.len());
    owned.extend(&mut upper);
    owned.push_str(chars.as_str());
    Cow::Owned(owned)
}

/// A deserializer whose object keys come out capitalized, at every depth.
struct Capitalized<D>(D);

macro_rules! forward {
    ($($method:ident)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> std::result::Result<V::Value, D::Error> {
                self.0.$method(Wrap(visitor))
            }
        )*
    };
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Capitalized<D> {
    type Error = D::Error;

    forward! {
        deserialize_any deserialize_bool
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64 deserialize_u128
        deserialize_f32 deserialize_f64 deserialize_char deserialize_str deserialize_string
        deserialize_bytes deserialize_byte_buf deserialize_option deserialize_unit
        deserialize_seq deserialize_map deserialize_identifier deserialize_ignored_any
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_unit_struct(name, Wrap(visitor))
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_newtype_struct(name, Wrap(visitor))
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_tuple(len, Wrap(visitor))
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_tuple_struct(name, len, Wrap(visitor))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_struct(name, fields, Wrap(visitor))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> std::result::Result<V::Value, D::Error> {
        self.0.deserialize_enum(name, variants, Wrap(visitor))
    }

    fn is_human_readable(&self) -> bool {
        self.0.is_human_readable()
    }
}

/// A visitor that capitalizes the keys of the maps and nested values it is given.
struct Wrap<V>(V);

macro_rules! pass {
    ($($method:ident: $ty:ty)*) => {
        $(
            fn $method<E: de::Error>(self, value: $ty) -> std::result::Result<Self::Value, E> {
                self.0.$method(value)
            }
        )*
    };
}

impl<'de, V: Visitor<'de>> Visitor<'de> for Wrap<V> {
    type Value = V::Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        self.0.expecting(formatter)
    }

    pass! {
        visit_bool: bool
        visit_i8: i8 visit_i16: i16 visit_i32: i32 visit_i64: i64 visit_i128: i128
        visit_u8: u8 visit_u16: u16 visit_u32: u32 visit_u64: u64 visit_u128: u128
        visit_f32: f32 visit_f64: f64 visit_char: char
        visit_str: &str visit_borrowed_str: &'de str visit_string: String
        visit_bytes: &[u8] visit_borrowed_bytes: &'de [u8] visit_byte_buf: Vec<u8>
    }

    fn visit_none<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
        self.0.visit_none()
    }

    fn visit_unit<E: de::Error>(self) -> std::result::Result<Self::Value, E> {
        self.0.visit_unit()
    }

    fn visit_some<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        self.0.visit_some(Capitalized(deserializer))
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        self.0.visit_newtype_struct(Capitalized(deserializer))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> std::result::Result<Self::Value, A::Error> {
        self.0.visit_seq(Wrap(seq))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> std::result::Result<Self::Value, A::Error> {
        self.0.visit_map(Wrap(map))
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> std::result::Result<Self::Value, A::Error> {
        self.0.visit_enum(Wrap(data))
    }
}

impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for Wrap<A> {
    type Error = A::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> std::result::Result<Option<T::Value>, A::Error> {
        self.0.next_element_seed(Seed(seed))
    }

    fn size_hint(&self) -> Option<usize> {
        self.0.size_hint()
    }
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Wrap<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> std::result::Result<Option<K::Value>, A::Error> {
        self.0.next_key_seed(KeySeed(seed))
    }

    fn next_value_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> std::result::Result<T::Value, A::Error> {
        self.0.next_value_seed(Seed(seed))
    }

    fn size_hint(&self) -> Option<usize> {
        self.0.size_hint()
    }
}

impl<'de, A: EnumAccess<'de>> EnumAccess<'de> for Wrap<A> {
    type Error = A::Error;
    type Variant = Wrap<A::Variant>;

    fn variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> std::result::Result<(T::Value, Self::Variant), A::Error> {
        let (value, variant) = self.0.variant_seed(seed)?;
        Ok((value, Wrap(variant)))
    }
}

impl<'de, A: VariantAccess<'de>> VariantAccess<'de> for Wrap<A> {
    type Error = A::Error;

    fn unit_variant(self) -> std::result::Result<(), A::Error> {
        self.0.unit_variant()
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> std::result::Result<T::Value, A::Error> {
        self.0.newtype_variant_seed(Seed(seed))
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> std::result::Result<V::Value, A::Error> {
        self.0.tuple_variant(len, Wrap(visitor))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> std::result::Result<V::Value, A::Error> {
        self.0.struct_variant(fields, Wrap(visitor))
    }
}

/// A seed whose value is read through [`Capitalized`].
struct Seed<T>(T);

impl<'de, T: DeserializeSeed<'de>> DeserializeSeed<'de> for Seed<T> {
    type Value = T::Value;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<T::Value, D::Error> {
        self.0.deserialize(Capitalized(deserializer))
    }
}

/// A seed for an object key: reads it as a string and hands it on capitalized.
struct KeySeed<K>(K);

impl<'de, K: DeserializeSeed<'de>> DeserializeSeed<'de> for KeySeed<K> {
    type Value = K::Value;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<K::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<'de, K: DeserializeSeed<'de>> Visitor<'de> for KeySeed<K> {
    type Value = K::Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an object key")
    }

    fn visit_borrowed_str<E: de::Error>(self, key: &'de str) -> std::result::Result<K::Value, E> {
        self.0.deserialize(Key::new(capitalize(Cow::Borrowed(key))))
    }

    fn visit_str<E: de::Error>(self, key: &str) -> std::result::Result<K::Value, E> {
        let key = capitalize(Cow::Borrowed(key)).into_owned();
        self.0.deserialize(Key::new(Cow::Owned(key)))
    }

    fn visit_string<E: de::Error>(self, key: String) -> std::result::Result<K::Value, E> {
        let key = match capitalize(Cow::Borrowed(&key)) {
            Cow::Borrowed(_) => key,
            Cow::Owned(capitalized) => capitalized,
        };
        self.0.deserialize(Key::new(Cow::Owned(key)))
    }
}

/// An object key, which also reads as a number for maps keyed by numbers.
struct Key<'de, E> {
    key: Cow<'de, str>,
    error: PhantomData<E>,
}

impl<'de, E> Key<'de, E> {
    fn new(key: Cow<'de, str>) -> Self {
        Self {
            key,
            error: PhantomData,
        }
    }

    fn parse<T: std::str::FromStr>(&self) -> std::result::Result<T, E>
    where
        E: de::Error,
    {
        self.key
            .parse()
            .map_err(|_| E::invalid_value(de::Unexpected::Str(&self.key), &"a number"))
    }
}

macro_rules! number {
    ($($method:ident: $ty:ty => $visit:ident)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> std::result::Result<V::Value, E> {
                visitor.$visit(self.parse::<$ty>()?)
            }
        )*
    };
}

impl<'de, E: de::Error> Deserializer<'de> for Key<'de, E> {
    type Error = E;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> std::result::Result<V::Value, E> {
        match self.key {
            Cow::Borrowed(key) => visitor.visit_borrowed_str(key),
            Cow::Owned(key) => visitor.visit_string(key),
        }
    }

    number! {
        deserialize_i8: i8 => visit_i8 deserialize_i16: i16 => visit_i16
        deserialize_i32: i32 => visit_i32 deserialize_i64: i64 => visit_i64
        deserialize_i128: i128 => visit_i128
        deserialize_u8: u8 => visit_u8 deserialize_u16: u16 => visit_u16
        deserialize_u32: u32 => visit_u32 deserialize_u64: u64 => visit_u64
        deserialize_u128: u128 => visit_u128
        deserialize_f32: f32 => visit_f32 deserialize_f64: f64 => visit_f64
        deserialize_bool: bool => visit_bool
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> std::result::Result<V::Value, E> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> std::result::Result<V::Value, E> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> std::result::Result<V::Value, E> {
        de::value::CowStrDeserializer::new(self.key).deserialize_enum(name, variants, visitor)
    }

    serde::forward_to_deserialize_any! {
        char str string bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::*;
    use crate::Error;

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(rename_all = "PascalCase")]
    struct Item {
        id: String,
        user_data: Option<UserData>,
        #[serde(default)]
        children: Vec<Item>,
        #[serde(default)]
        widths: BTreeMap<u32, String>,
        #[serde(default)]
        tags: HashMap<String, String>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(rename_all = "PascalCase")]
    struct UserData {
        is_favorite: bool,
    }

    #[test]
    fn decode_uppercases_first_letter_recursively() {
        let input = json!({"localAddress":"a","items":[{"id":"1","userData":{"isFavorite":true}}]});
        let expected =
            json!({"LocalAddress":"a","Items":[{"Id":"1","UserData":{"IsFavorite":true}}]});
        let decoded: Value = decode("route", input.to_string().as_bytes()).unwrap();
        assert_eq!(decoded, expected);
    }

    #[test]
    fn decode_keeps_pascal_case_and_values() {
        let input = json!({"Name":"camelCase value","éclair":"x"});
        let decoded: Value = decode("route", input.to_string().as_bytes()).unwrap();
        assert_eq!(decoded, json!({"Name":"camelCase value","Éclair":"x"}));
    }

    #[test]
    fn decode_reads_both_casings_into_structs() {
        let camel =
            br#"{"id":"1","userData":{"isFavorite":true},"children":[{"id":"2","userData":null}],
            "widths":{"320":"a","10":"b"},"tags":{"abc":"x","Def":"y"}}"#;
        let pascal =
            br#"{"Id":"1","UserData":{"IsFavorite":true},"Children":[{"Id":"2","UserData":null}],
            "Widths":{"320":"a","10":"b"},"Tags":{"Abc":"x","Def":"y"}}"#;
        let camel: Item = decode("route", camel).unwrap();
        let pascal: Item = decode("route", pascal).unwrap();
        assert_eq!(camel, pascal);
        assert_eq!(camel.user_data, Some(UserData { is_favorite: true }));
        assert_eq!(camel.children[0].id, "2");
        assert_eq!(camel.widths.keys().copied().collect::<Vec<_>>(), [10, 320]);
        assert_eq!(camel.tags["Abc"], "x");
    }

    #[test]
    fn decode_decodes_escaped_keys() {
        let decoded: Value = decode("route", br#"{"id":"1"}"#).unwrap();
        assert_eq!(decoded, json!({"Id":"1"}));
    }

    #[test]
    fn decode_rejects_trailing_data() {
        assert!(decode::<Value>("route", br#"{"a":1} x"#).is_err());
    }

    #[test]
    fn decode_reports_route_on_html() {
        let err =
            decode::<serde_json::Value>("System/Info/Public", b"<!DOCTYPE html>").unwrap_err();
        match err {
            Error::Decode { route, .. } => assert_eq!(route, "System/Info/Public"),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
