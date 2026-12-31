//! In the app's preferences, sealed by a key that stays in Android's keystore.

use std::sync::{Mutex, PoisonError};

use jni::JNIEnv;
use jni::errors::Result as Java;
use jni::objects::{JByteArray, JObject, JValue};

use super::Secrets;
use crate::android as java;

const STORE: &str = "AndroidKeyStore";
const ENCRYPT: i32 = 1;
const DECRYPT: i32 = 2;
const IV: usize = 12;
const TAG_BITS: i32 = 128;
const KEY_BITS: i32 = 256;
const NO_WRAP: i32 = 2;
const EDITOR: &str = "Landroid/content/SharedPreferences$Editor;";
const BUILDER: &str = "Landroid/security/keystore/KeyGenParameterSpec$Builder;";

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn full(place: &Secrets, name: &str) -> String {
    format!("{}/{name}", place.service)
}

pub fn set(place: &Secrets, name: &str, secret: &str) -> Result<(), String> {
    let name = &full(place, name);
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    java::with_context(|env, context| {
        let key = key(env, place.key)?;
        let cipher = cipher(env)?;
        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;)V",
            &[JValue::Int(ENCRYPT), JValue::Object(&key)],
        )?;
        let sealed = finish(env, &cipher, name, secret.as_bytes())?;
        let iv = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
        let mut all = env.convert_byte_array(JByteArray::from(iv))?;
        all.extend(sealed);
        let text = encode(env, &all)?;
        let name = env.new_string(name)?;
        change(
            env,
            context,
            place.file,
            "putString",
            &format!("(Ljava/lang/String;Ljava/lang/String;){EDITOR}"),
            &[JValue::Object(&name), JValue::Object(&text)],
        )
    })
    .filter(|written| *written)
    .map(|_| ())
    .ok_or_else(|| "Android did not keep the secret".to_owned())
}

pub fn get(place: &Secrets, name: &str) -> Result<Option<String>, String> {
    let name = &full(place, name);
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let failed = || "Android did not give the secret back".to_owned();
    let secret = java::with_context(|env, context| {
        let kept = java::preferences(env, context, place.file)?;
        let nothing = JObject::null();
        let entry = env.new_string(name)?;
        let text = env
            .call_method(
                &kept,
                "getString",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&entry), JValue::Object(&nothing)],
            )?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let all = decode(env, &text)?;
        let Some((iv, sealed)) = all.split_at_checked(IV) else {
            return Err(jni::errors::Error::NullPtr("the secret"));
        };
        let key = key(env, place.key)?;
        let cipher = cipher(env)?;
        let iv = env.byte_array_from_slice(iv)?;
        let settings = env.new_object(
            "javax/crypto/spec/GCMParameterSpec",
            "(I[B)V",
            &[JValue::Int(TAG_BITS), JValue::Object(&iv)],
        )?;
        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[
                JValue::Int(DECRYPT),
                JValue::Object(&key),
                JValue::Object(&settings),
            ],
        )?;
        finish(env, &cipher, name, sealed).map(Some)
    })
    .ok_or_else(failed)?;
    secret
        .map(String::from_utf8)
        .transpose()
        .map_err(|_| failed())
}

pub fn delete(place: &Secrets, name: &str) -> Result<(), String> {
    let name = &full(place, name);
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    java::with_context(|env, context| {
        let name = env.new_string(name)?;
        let name = [JValue::Object(&name)];
        let remove = format!("(Ljava/lang/String;){EDITOR}");
        change(env, context, place.file, "remove", &remove, &name)
    })
    .filter(|removed| *removed)
    .map(|_| ())
    .ok_or_else(|| "Android did not remove the secret".to_owned())
}

/// Changes the preferences, and says whether they reached the disk.
fn change(
    env: &mut JNIEnv,
    context: &JObject,
    file: &str,
    method: &str,
    signature: &str,
    with: &[JValue],
) -> Java<bool> {
    let kept = java::preferences(env, context, file)?;
    let editor = env.call_method(&kept, "edit", format!("(){EDITOR}"), &[])?;
    let editor = editor.l()?;
    env.call_method(&editor, method, signature, with)?;
    env.call_method(&editor, "commit", "()Z", &[])?.z()
}

fn cipher<'a>(env: &mut JNIEnv<'a>) -> Java<JObject<'a>> {
    let kind = env.new_string("AES/GCM/NoPadding")?;
    let make = "(Ljava/lang/String;)Ljavax/crypto/Cipher;";
    let kind = [JValue::Object(&kind)];
    env.call_static_method("javax/crypto/Cipher", "getInstance", make, &kind)?
        .l()
}

/// Seals or opens `data`, which only fits the secret's own name.
fn finish(env: &mut JNIEnv, cipher: &JObject, name: &str, data: &[u8]) -> Java<Vec<u8>> {
    let name = env.byte_array_from_slice(name.as_bytes())?;
    env.call_method(cipher, "updateAAD", "([B)V", &[JValue::Object(&name)])?;
    let data = env.byte_array_from_slice(data)?;
    let done = env.call_method(cipher, "doFinal", "([B)[B", &[JValue::Object(&data)])?;
    env.convert_byte_array(JByteArray::from(done.l()?))
}

fn encode<'a>(env: &mut JNIEnv<'a>, data: &[u8]) -> Java<JObject<'a>> {
    let data = env.byte_array_from_slice(data)?;
    env.call_static_method(
        "android/util/Base64",
        "encodeToString",
        "([BI)Ljava/lang/String;",
        &[JValue::Object(&data), JValue::Int(NO_WRAP)],
    )?
    .l()
}

fn decode(env: &mut JNIEnv, text: &JObject) -> Java<Vec<u8>> {
    let data = env
        .call_static_method(
            "android/util/Base64",
            "decode",
            "(Ljava/lang/String;I)[B",
            &[JValue::Object(text), JValue::Int(NO_WRAP)],
        )?
        .l()?;
    env.convert_byte_array(JByteArray::from(data))
}

/// The key by its name, made the first time.
fn key<'a>(env: &mut JNIEnv<'a>, alias: &str) -> Java<JObject<'a>> {
    let store_name = env.new_string(STORE)?;
    let store = env
        .call_static_method(
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&store_name)],
        )?
        .l()?;
    let nothing = JObject::null();
    env.call_method(
        &store,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[JValue::Object(&nothing)],
    )?;
    let alias = env.new_string(alias)?;
    let key = env
        .call_method(
            &store,
            "getKey",
            "(Ljava/lang/String;[C)Ljava/security/Key;",
            &[JValue::Object(&alias), JValue::Object(&nothing)],
        )?
        .l()?;
    if !key.is_null() {
        return Ok(key);
    }

    let kind = env.new_string("AES")?;
    let maker = env
        .call_static_method(
            "javax/crypto/KeyGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[JValue::Object(&kind), JValue::Object(&store_name)],
        )?
        .l()?;
    let builder = env.new_object(
        "android/security/keystore/KeyGenParameterSpec$Builder",
        "(Ljava/lang/String;I)V",
        &[JValue::Object(&alias), JValue::Int(ENCRYPT | DECRYPT)],
    )?;
    let several = format!("([Ljava/lang/String;){BUILDER}");
    let modes = java::strings(env, &["GCM"])?;
    let modes = [JValue::Object(&modes)];
    env.call_method(&builder, "setBlockModes", &several, &modes)?;
    let paddings = java::strings(env, &["NoPadding"])?;
    let paddings = [JValue::Object(&paddings)];
    env.call_method(&builder, "setEncryptionPaddings", &several, &paddings)?;
    let size = [JValue::Int(KEY_BITS)];
    env.call_method(&builder, "setKeySize", format!("(I){BUILDER}"), &size)?;
    let settings = "()Landroid/security/keystore/KeyGenParameterSpec;";
    let settings = env.call_method(&builder, "build", settings, &[])?.l()?;
    env.call_method(
        &maker,
        "init",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Object(&settings)],
    )?;
    env.call_method(&maker, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
        .l()
}
